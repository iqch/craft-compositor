#![forbid(unsafe_code)]

use composition_core::{Frame, Graph, NodeId, NodeOp, Pixel, PreparedGraph, RenderSettings};
mod push_pull;
use composition_node_api::{RasterFormat, Region};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    pub stripe_rows: u32,
    pub workers: usize,
}

impl RenderOptions {
    pub fn validate(self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.width > 32768 || self.height > 32768 {
            return Err("render dimensions must be within 1..32768".into());
        }
        if self.stripe_rows == 0 || self.stripe_rows > 256 || (self.width as u64) * (self.stripe_rows as u64) > 4_194_304 {
            return Err("stripe must have 1..256 rows and at most 4194304 pixels".into());
        }
        if self.workers == 0 || self.workers > 32 {
            return Err("worker count must be within 1..32".into());
        }
        Ok(())
    }
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { width: 640, height: 360, stripe_rows: 16, workers: 4 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct RenderStripe {
    pub revision: u64,
    pub region: ImageRegion,
    pub pixels: Vec<Pixel>,
}

#[derive(Clone, Debug)]
pub enum RenderEvent {
    Stripe(RenderStripe),
    Completed { revision: u64 },
    Cancelled { revision: u64 },
    Failed { revision: u64, reason: String },
}

pub trait RegionSource: Send + Sync {
    fn supports_parallel_roi(&self) -> bool { false }

    fn read_region(&self, node: NodeId, region: ImageRegion, canvas: (u32, u32)) -> Result<Option<Arc<Frame>>, String>;

    /// Immutable native CN.007 snapshots for the requested render frame.
    /// This side channel is independent of the raster ROI and may be empty.
    fn read_native_curves(&self, _node: NodeId, _frame: i32) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> { Ok(None) }

    fn describe_raster(&self, _node: NodeId) -> Result<Option<RasterFormat>, String> {
        Ok(None)
    }
}

#[derive(Default)]
pub struct FrameSources {
    pub frames: HashMap<NodeId, Arc<Frame>>,
}

impl FrameSources {
    pub fn insert(&mut self, node: NodeId, frame: Arc<Frame>) {
        self.frames.insert(node, frame);
    }
}

impl RegionSource for FrameSources {
    fn supports_parallel_roi(&self) -> bool { true }
    fn describe_raster(&self, node: NodeId) -> Result<Option<RasterFormat>, String> {
        Ok(self.frames.get(&node).map(|frame| RasterFormat::rgba32f(Some([frame.width, frame.height]))))
    }

    fn read_region(&self, node: NodeId, region: ImageRegion, canvas: (u32, u32)) -> Result<Option<Arc<Frame>>, String> {
        let Some(frame) = self.frames.get(&node) else { return Ok(None) };
        if frame.width != canvas.0 || frame.height != canvas.1 || frame.pixels.len() != (canvas.0 as usize) * (canvas.1 as usize) {
            return Err(format!("source {node} dimensions do not match canvas"));
        }
        if region.x.checked_add(region.width).is_none_or(|right| right > frame.width) || region.y.checked_add(region.height).is_none_or(|bottom| bottom > frame.height) {
            return Err(format!("source {node} region exceeds canvas"));
        }
        let mut pixels = Vec::with_capacity((region.width as usize) * (region.height as usize));
        for y in region.y..(region.y + region.height) {
            let offset = (y as usize) * (canvas.0 as usize) + (region.x as usize);
            pixels.extend_from_slice(&frame.pixels[offset..offset + region.width as usize]);
        }
        Ok(Some(Arc::new(Frame { width: region.width, height: region.height, pixels })))
    }
}

#[derive(Clone, Default)]
pub struct RenderEngine {
    generation: Arc<AtomicU64>,
}

impl RenderEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn submit(&self, prepared: Arc<PreparedGraph>, sources: Arc<dyn RegionSource>) -> RenderStream {
        self.submit_pull(prepared, Arc::new(RegionSourceAdapter { source: sources }))
    }

    pub fn start(&self, graph: Arc<Graph>, output: NodeId, options: RenderOptions, sources: Arc<dyn RegionSource>) -> RenderStream {
        let revision = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let generation = Arc::clone(&self.generation);
        let (sender, receiver) = mpsc::sync_channel(2);
        let color = craft_nurbs::color::cms::active();
        thread::spawn(move || craft_nurbs::color::cms::with_active(color, || {
            let result = render_stripes(&graph, output, options, sources.as_ref(), revision, &generation, |stripe| {
                send_event(&sender, RenderEvent::Stripe(stripe), &generation, revision)
            });
            let final_event = match result {
                Ok(()) => RenderEvent::Completed { revision },
                Err(reason) if generation.load(Ordering::Acquire) != revision || reason == "render cancelled" => RenderEvent::Cancelled { revision },
                Err(reason) => RenderEvent::Failed { revision, reason },
            };
            if generation.load(Ordering::Acquire) == revision {
                let _ = send_event(&sender, final_event, &generation, revision);
            } else {
                let _ = sender.try_send(final_event);
            }
        }));
        RenderStream { revision, receiver, generation: Arc::clone(&self.generation) }
    }
}

fn send_event(sender: &mpsc::SyncSender<RenderEvent>, event: RenderEvent, generation: &AtomicU64, revision: u64) -> Result<(), String> {
    let mut pending = event;
    loop {
        if generation.load(Ordering::Acquire) != revision { return Err("render cancelled".into()) }
        match sender.try_send(pending) {
            Ok(()) => return Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => return Err("render subscriber disconnected".into()),
            Err(mpsc::TrySendError::Full(event)) => {
                pending = event;
                thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

pub struct RenderStream {
    pub revision: u64,
    receiver: mpsc::Receiver<RenderEvent>,
    generation: Arc<AtomicU64>,
}

impl RenderStream {
    pub fn try_next(&self) -> Result<RenderEvent, mpsc::TryRecvError> {
        self.receiver.try_recv()
    }
}

impl Iterator for RenderStream {
    type Item = RenderEvent;

    fn next(&mut self) -> Option<Self::Item> {
        self.receiver.recv().ok()
    }
}

impl Drop for RenderStream {
    fn drop(&mut self) {
        let _ = self.generation.compare_exchange(self.revision, self.revision + 1, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn collect_source_nodes(graph: &Graph, output: NodeId) -> Result<Vec<NodeId>, String> {
    fn visit(graph: &Graph, id: NodeId, visited: &mut HashSet<NodeId>, result: &mut Vec<NodeId>) -> Result<(), String> {
        if !visited.insert(id) { return Ok(()) }
        let node = graph.node(id).ok_or_else(|| format!("missing node {id}"))?;
        if node.disabled {
            if let Some(source) = node.inputs.first().and_then(|source| *source) {
                visit(graph, source, visited, result)?;
            }
            return Ok(());
        }
        match &node.op {
            NodeOp::ImageInput | NodeOp::ExternalSource { .. } | NodeOp::Read { .. } => result.push(id),
            NodeOp::Solid { .. } => {},
            NodeOp::Placeholder { .. } => {
                if let Some(source) = node.inputs.first().and_then(|source| *source) {
                    visit(graph, source, visited, result)?;
                }
            },
            NodeOp::Background { .. } | NodeOp::Checkerboard { .. } => {
                for source in node.inputs.iter().flatten() {
                    visit(graph, *source, visited, result)?;
                }
            },
            _ => {
                for source in node.inputs.iter().flatten() {
                    visit(graph, *source, visited, result)?;
                }
            }
        }
        Ok(())
    }
    let mut result = Vec::new();
    visit(graph, output, &mut HashSet::new(), &mut result)?;
    Ok(result)
}

fn materialize_sources(graph: &Graph, output: NodeId, options: RenderOptions, sources: &dyn RegionSource) -> Result<FrameSources, String> {
    let mut materialized = FrameSources::default();
    for node in collect_source_nodes(graph, output)? {
        let dimensions = sources.describe_raster(node)?.and_then(|format| format.dimensions).unwrap_or([options.width, options.height]);
        let region = ImageRegion { x: 0, y: 0, width: dimensions[0], height: dimensions[1] };
        if let Some(frame) = sources.read_region(node, region, (dimensions[0], dimensions[1]))? {
            if frame.width != dimensions[0] || frame.height != dimensions[1] || frame.pixels.len() != dimensions[0] as usize * dimensions[1] as usize {
                return Err(format!("external source {node} returned an invalid raster"));
            }
            materialized.insert(node, frame);
        }
    }
    Ok(materialized)
}

pub fn render_stripes<F>(graph: &Graph, output: NodeId, options: RenderOptions, sources: &dyn RegionSource, revision: u64, generation: &AtomicU64, mut emit: F) -> Result<(), String>
where
    F: FnMut(RenderStripe) -> Result<(), String>,
{
    options.validate()?;
    graph.validate().map_err(|error| error.to_string())?;
    if generation.load(Ordering::Acquire) != revision { return Err("render cancelled".into()); }
    let mut settings = RenderSettings::for_output(output, options.width, options.height);
    settings.stripe_rows = options.stripe_rows;
    settings.workers = options.workers;
    let prepared = Arc::new(PreparedGraph::new(graph.clone(), settings)?);
    let inputs = materialize_sources(graph, output, options, sources)?;
    let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(inputs) }))?;
    executor.raster_bands(output, 0, 1, (options.width, options.height), Region { x: 0, y: 0, width: options.width, height: options.height }, options.stripe_rows, || generation.load(Ordering::Acquire) != revision, |region, pixels, _| {
        emit(RenderStripe { revision, region: ImageRegion { x: region.x, y: region.y, width: region.width, height: region.height }, pixels })
    })
}

pub fn render_prepared(prepared: &PreparedGraph, sources: &dyn RegionSource) -> Result<Frame, String> {
    prepared.validate()?;
    let render = &prepared.render;
    let options = RenderOptions { width: render.width, height: render.height, stripe_rows: render.stripe_rows, workers: render.workers };
    let frames = materialize_sources(&prepared.graph, render.output, options, sources)?;
    render_prepared_pull(Arc::new(prepared.clone()), Arc::new(RegionSourceAdapter { source: Arc::new(frames) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{MergeOperation, Pixel};

    fn graph() -> (Graph, NodeId) {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ImageInput, "ImageInput").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 1920, height: 1080 }, "Background").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Merge").unwrap();
        graph.connect(source, merge, 0).unwrap();
        graph.connect(background, merge, 1).unwrap();
        (graph, merge)
    }

    #[test]
    fn stripe_render_matches_full_frame() {
        let (graph, output) = graph();
        let source_id = graph.nodes().iter().find(|node| matches!(node.op, NodeOp::ImageInput)).unwrap().id;
        let source = Arc::new(Frame { width: 9, height: 37, pixels: (0..333).map(|n| Pixel::from_straight([n as f32 / 333.0, 0.4, 0.6, 1.0])).collect() });
        let mut sources = FrameSources::default();
        sources.insert(source_id, Arc::clone(&source));
        let settings = RenderSettings::for_output(output, 9, 37);
        let prepared = PreparedGraph::new(graph.clone(), settings).unwrap();
        let expected = render_prepared(&prepared, &sources).unwrap();
        let options = RenderOptions { width: 9, height: 37, stripe_rows: 16, workers: 3 };
        let generation = AtomicU64::new(7);
        let mut actual = Vec::new();
        let mut rows = Vec::new();
        render_stripes(&graph, output, options, &sources, 7, &generation, |stripe| {
            rows.push((stripe.region.y, stripe.region.height));
            actual.extend(stripe.pixels);
            Ok(())
        }).unwrap();
        assert_eq!(rows, vec![(0, 16), (16, 16), (32, 5)]);
        assert_eq!(actual, expected.pixels);
    }

    #[test]
    fn next_revision_cancels_old_render() {
        let mut graph = Graph::new();
        let node = graph.add(NodeOp::Background { rgba: [0.3, 0.4, 0.5, 1.0], width: 1920, height: 1080 }, "Background").unwrap();
        let generation = AtomicU64::new(3);
        let options = RenderOptions { width: 9, height: 37, stripe_rows: 16, workers: 2 };
        let outcome = render_stripes(&graph, node, options, &FrameSources::default(), 2, &generation, |_| Ok(()));
        assert!(outcome.unwrap_err().contains("cancelled"));
    }

    #[test]
    fn engine_streams_completed_revision_without_gui() {
        let mut graph = Graph::new();
        let node = graph.add(NodeOp::Background { rgba: [0.3, 0.4, 0.5, 1.0], width: 1920, height: 1080 }, "Background").unwrap();
        let engine = RenderEngine::new();
        let stream = engine.start(Arc::new(graph), node, RenderOptions { width: 9, height: 35, stripe_rows: 16, workers: 2 }, Arc::new(FrameSources::default()));
        let events: Vec<_> = stream.collect();
        assert_eq!(events.iter().filter(|event| matches!(event, RenderEvent::Stripe(_))).count(), 3);
        assert!(matches!(events.last(), Some(RenderEvent::Completed { .. })));
    }


    #[test]
    fn prepared_graph_controls_every_render_setting() {
        let mut graph = Graph::new();
        let output = graph.add(NodeOp::Background { rgba: [0.2, 0.3, 0.4, 1.0], width: 1920, height: 1080 }, "Background").unwrap();
        let mut settings = composition_core::RenderSettings::for_output(output, 7, 35);
        settings.stripe_rows = 16;
        settings.workers = 2;
        let prepared = PreparedGraph::new(graph, settings).unwrap();
        let frame = render_prepared(&prepared, &FrameSources::default()).unwrap();
        assert_eq!((frame.width, frame.height, frame.pixels.len()), (7, 35, 245));
        assert_eq!(frame.pixel(0, 0).unwrap().straight(), [0.2, 0.3, 0.4, 1.0]);
        let events: Vec<_> = RenderEngine::new().submit(Arc::new(prepared), Arc::new(FrameSources::default())).collect();
        assert_eq!(events.iter().filter(|event| matches!(event, RenderEvent::Stripe(_))).count(), 3);
        assert!(matches!(events.last(), Some(RenderEvent::Completed { .. })));
    }

    #[test]
    fn output_node_uses_pull_registry_without_legacy_evaluator() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let output = graph.add(NodeOp::Output, "Output").unwrap();
        graph.connect(source, output, 0).unwrap();
        let prepared = PreparedGraph::new(graph, RenderSettings::for_output(output, 2, 3)).unwrap();
        let mut sources = FrameSources::default();
        sources.insert(source, Arc::new(Frame { width: 2, height: 3, pixels: vec![Pixel::from_straight([0.15, 0.3, 0.45, 1.0]); 6] }));
        let result = render_prepared(&prepared, &sources).unwrap();
        assert_eq!((result.width, result.height, result.pixels.len()), (2, 3, 6));
        assert_eq!(result.pixel(1, 2).unwrap().straight(), [0.15, 0.3, 0.45, 1.0]);
    }

    #[test]
    fn placeholder_with_connected_input_preserves_raster() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let placeholder = graph.add(NodeOp::Placeholder { inputs: 1, outputs: 1 }, "Missing").unwrap();
        graph.connect(source, placeholder, 0).unwrap();
        let prepared = PreparedGraph::new(graph.clone(), RenderSettings::for_output(placeholder, 2, 2)).unwrap();
        let pixels = vec![
            Pixel::from_straight([0.2, 0.4, 0.8, 1.0]),
            Pixel::from_straight([0.8, 0.4, 0.2, 0.5]),
            Pixel::from_straight([0.0, 0.0, 0.0, 0.0]),
            Pixel::from_straight([1.0, 0.0, 0.5, 0.25]),
        ];
        let mut sources = FrameSources::default();
        sources.insert(source, Arc::new(Frame { width: 2, height: 2, pixels: pixels.clone() }));
        let result = render_prepared(&prepared, &sources).unwrap();
        assert_eq!((result.width, result.height), (2, 2));
        assert_eq!(result.pixels, pixels);
        let generation = AtomicU64::new(1);
        let mut stripes = Vec::new();
        render_stripes(&graph, placeholder, RenderOptions { width: 2, height: 2, stripe_rows: 1, workers: 1 }, &sources, 1, &generation, |stripe| {
            stripes.extend(stripe.pixels);
            Ok(())
        }).unwrap();
        assert_eq!(stripes, pixels);
    }

    #[test]
    fn placeholder_source_discovery_follows_only_first_input() {
        let mut graph = Graph::new();
        let first = graph.add(NodeOp::ImageInput, "First").unwrap();
        let second = graph.add(NodeOp::ImageInput, "Second").unwrap();
        let inner = graph.add(NodeOp::Placeholder { inputs: 2, outputs: 1 }, "Missing inner").unwrap();
        let outer = graph.add(NodeOp::Placeholder { inputs: 1, outputs: 1 }, "Missing outer").unwrap();
        graph.connect(second, inner, 1).unwrap();
        graph.connect(inner, outer, 0).unwrap();
        assert!(collect_source_nodes(&graph, outer).unwrap().is_empty());
        graph.connect(first, inner, 0).unwrap();
        assert_eq!(collect_source_nodes(&graph, outer).unwrap(), vec![first]);
    }

    #[test]
    fn spatial_line_is_visible_over_opaque_red_background_through_raster_pipeline() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 64, height: 48 }, "Background").unwrap();
        let mut operation = NodeOp::line_default();
        if let NodeOp::Line { first, second, first_name, second_name, width, .. } = &mut operation {
            *first = [10.0, 30.0];
            *second = [54.0, 18.0];
            *width = 10.0;
            first_name.clear();
            second_name.clear();
        }
        let line = graph.add(operation, "Line").unwrap();
        graph.connect(background, line, 0).unwrap();
        let prepared = PreparedGraph::new(graph, RenderSettings::for_output(line, 64, 48)).unwrap();
        let frame = render_prepared(&prepared, &FrameSources::default()).unwrap();
        let center = frame.pixel(32, 24).unwrap().straight();
        assert!(center[0] > 0.98 && center[1] > 0.98 && center[2] > 0.98 && center[3] > 0.98, "Line over red must produce an opaque white stroke: {center:?}");
        let outside = frame.pixel(32, 5).unwrap().straight();
        assert!(outside[0] > 0.98 && outside[1] < 0.02 && outside[2] < 0.02, "Outside the stroke the red background must remain intact: {outside:?}");
    }

    #[test]
    fn spatial_four_points_identity_does_not_lose_raster_in_pull_pipeline() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.2, 0.4, 0.8, 1.0], width: 32, height: 24 }, "Background").unwrap();
        let points = graph.add(NodeOp::four_points_default(), "4Points").unwrap();
        graph.connect(background, points, 0).unwrap();
        let prepared = PreparedGraph::new(graph, RenderSettings::for_output(points, 32, 24)).unwrap();
        let frame = render_prepared(&prepared, &FrameSources::default()).unwrap();
        let center = frame.pixel(16, 12).unwrap().straight();
        assert!((center[0] - 0.2).abs() < 0.01 && (center[1] - 0.4).abs() < 0.01 && (center[2] - 0.8).abs() < 0.01 && center[3] > 0.98, "Identity 4Points must preserve the raster: {center:?}");
    }

    #[test]
    fn spatial_symmetry_mirror_keeps_solid_raster_in_pull_pipeline() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.3, 0.2, 0.6, 1.0], width: 32, height: 24 }, "Background").unwrap();
        let symmetry = graph.add(NodeOp::symmetry_default(), "Symmetry").unwrap();
        graph.connect(background, symmetry, 0).unwrap();
        let prepared = PreparedGraph::new(graph, RenderSettings::for_output(symmetry, 32, 24)).unwrap();
        let frame = render_prepared(&prepared, &FrameSources::default()).unwrap();
        let center = frame.pixel(16, 12).unwrap().straight();
        assert!((center[0] - 0.3).abs() < 0.01 && (center[1] - 0.2).abs() < 0.01 && (center[2] - 0.6).abs() < 0.01 && center[3] > 0.98, "Mirror Symmetry must preserve an opaque uniform image: {center:?}");
    }

    #[test]
    fn missing_ofx_plugin_returns_error_from_registered_kernel() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Ofx { plugin_identifier: "missing".into(), plugin_path: "missing.ofx".into(), inputs: 0, input_names: Vec::new(), parameter_layout: Vec::new(), parameters: Default::default(), controls_description: String::new() }, "Ofx").unwrap();
        let generation = AtomicU64::new(1);
        let result = render_stripes(&graph, id, RenderOptions { width: 2, height: 2, stripe_rows: 1, workers: 1 }, &FrameSources::default(), 1, &generation, |_| Ok(()));
        let reason = result.unwrap_err();
        assert!(reason.contains("OFX") || reason.contains("missing"));
    }

}

pub mod pull;
pub use pull::{scoped_node_diagnostics_for_frame, NodeDiagnosticsByScope, node_diagnostics_for_frame, clear_node_diagnostics_for_frame, NodeExecutionStats, render_prepared_pull, render_prepared_pull_with_context, CacheStats, EvaluationContext, ExecutionContext, PacketExecutor, RegionSourceAdapter};

mod scheduler;
pub use scheduler::{scheduler_stats, SchedulerStats};
