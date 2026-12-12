use crate::ProjectSettings;
use composition_core::{Frame, Graph, NodeId, NodeOp, PreparedGraph, RenderSettings};
use composition_engine::{ExecutionContext, PacketExecutor};
use composition_io_files::{EncodedFrame, FileSink, FileSource, MemorySink};
use composition_node_api::{ExternalSource, Region};
#[cfg(test)]
use composition_node_api::RASTER_CHANNEL;
use std::collections::HashSet;
use serde_json::Value;
use composecraft_ofx::describe_output;
use std::sync::Arc;

pub fn connected_writer(graph: &Graph, output: NodeId) -> Option<NodeId> {
    let node = graph.node(output)?;
    match &node.op {
        NodeOp::Write { .. } => Some(output),
        NodeOp::Viewer => node.inputs.first().copied().flatten().and_then(|id| graph.node(id)).and_then(|node| match &node.op { NodeOp::Write { .. } => Some(node.id), _ => None }),
        _ => None,
    }
}

fn node_output_size(graph: &Graph, node_id: NodeId, describe_reader: &dyn Fn(NodeId) -> Result<[u32; 2], String>, project: [u32; 2], frame: i32, context: &composition_core::ContextNode, seen: &mut HashSet<NodeId>) -> Result<[u32; 2], String> {
    if !seen.insert(node_id) {
        return Err(format!("cycle while resolving output size at node {node_id}"));
    }
    let result = (|| {
        let node = graph.node(node_id).ok_or_else(|| format!("missing node {node_id}"))?;
        if node.disabled {
            return node.inputs.first().copied().flatten().ok_or_else(|| format!("disabled node {node_id} has no input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen));
        }
        let operation = graph.resolved_operation(node_id, frame, context)?;
        match &operation {
            NodeOp::Viewer | NodeOp::Output | NodeOp::ContainerOutput { .. } => node.inputs.first().copied().flatten().ok_or_else(|| format!("node {node_id} has no input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::Write { format, force_resolution, .. } => {
                let forced_size = if *force_resolution { format.as_ref().and_then(|value| value.dimensions) } else { None };
                if let Some(dimensions) = forced_size {
                    Ok(dimensions)
                } else {
                    node.inputs.first().copied().flatten().ok_or_else(|| format!("Writer {node_id} has no raster input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen))
                }
            }
            NodeOp::Push { fallback_frame, .. } => {
                let slot = if *fallback_frame == Some(frame) || node.inputs.first().copied().flatten().is_none() { 1 } else { 0 };
                node.inputs.get(slot).copied().flatten().map(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)).unwrap_or(Ok(project))
            },
            NodeOp::Pull { source, .. } => {
                let pushes: Vec<_> = graph.nodes().iter().filter(|candidate| candidate.name == *source && matches!(candidate.op, NodeOp::Push { .. }) && !candidate.disabled).collect();
                match pushes.as_slice() {
                    [] => Ok(project),
                    [push] => match node_output_size(graph, push.id, describe_reader, project, frame, context, seen) {
                        Ok(size) => Ok(size),
                        Err(error) if error.starts_with("cycle while resolving output size") => {
                            if let Some(fallback) = push.inputs.get(1).copied().flatten() {
                                node_output_size(graph, fallback, describe_reader, project, frame, context, seen)
                            } else {
                                Ok(project)
                            }
                        },
                        Err(error) => Err(error),
                    },
                    _ => Err(format!("Pull source '{source}' refers to multiple enabled Push nodes")),
                }
            },
            NodeOp::Blur { .. } | NodeOp::Invert | NodeOp::Exposure { .. } | NodeOp::Pan { .. } | NodeOp::Transform { .. } | NodeOp::Crop { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::Displace { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::AlphaMult { .. } | NodeOp::Flip { .. } | NodeOp::FourPoints { .. } | NodeOp::Symmetry { .. } | NodeOp::Line { .. } => node.inputs.first().copied().flatten().ok_or_else(|| format!("node {node_id} has no input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } => node.inputs.first().copied().flatten().or_else(|| node.inputs.get(1).copied().flatten()).ok_or_else(|| format!("ChannelMath {node_id} has neither A nor B input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::Merge { operation: composition_core::MergeOperation::Transient, .. } => node.inputs.first().copied().flatten().ok_or_else(|| format!("Merge {node_id} Transient has no input A")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::Merge { format_source, swap, .. } => node.inputs.get(format_source.input_index() ^ (*swap as usize)).copied().flatten().ok_or_else(|| format!("Merge {node_id} has no selected format source input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::Over => node.inputs.get(1).copied().flatten().ok_or_else(|| format!("Over {node_id} has no background input")).and_then(|upstream| node_output_size(graph, upstream, describe_reader, project, frame, context, seen)),
            NodeOp::Background { width, height, .. } | NodeOp::Checkerboard { width, height, .. } => {
                if let Some(upstream) = node.inputs.first().copied().flatten() {
                    node_output_size(graph, upstream, describe_reader, project, frame, context, seen)
                } else {
                    Ok([*width, *height])
                }
            }
            NodeOp::Shape { options, .. } | NodeOp::Ramp { options, .. } | NodeOp::PolyCurve { options, .. } | NodeOp::CurveRegion { options, .. } => {
                if node.input_outputs.first().copied().unwrap_or(0) == 0 { if let Some(upstream) = node.inputs.first().copied().flatten() { return node_output_size(graph, upstream, describe_reader, project, frame, context, seen); } }
                Ok([options.width, options.height])
            }
            NodeOp::SdfMeta { options, .. } => Ok([options.width, options.height]),
            NodeOp::Pattern { settings } | NodeOp::VectorField { settings, .. } => Ok([settings.width, settings.height]),
            NodeOp::Fit { width, height, .. } => {
                if let Some(size_source) = node.inputs.get(1).copied().flatten() {
                    node_output_size(graph, size_source, describe_reader, project, frame, context, seen).or(Ok([*width, *height]))
                } else {
                    Ok([*width, *height])
                }
            }
            NodeOp::ParticleRender { apply_to_input, fallback_width, fallback_height, .. } => {
                let fallback = [(*fallback_width).max(1), (*fallback_height).max(1)];
                if !apply_to_input { return Ok(fallback); }
                if let Some(source) = node.inputs.get(1).copied().flatten() {
                    return node_output_size(graph, source, describe_reader, project, frame, context, seen).or(Ok(fallback));
                }
                if let Some(source) = node.inputs.first().copied().flatten() {
                    return node_output_size(graph, source, describe_reader, project, frame, context, seen).or(Ok(fallback));
                }
                Ok(fallback)
            },
            NodeOp::DataFilter { excluded } if excluded.iter().any(|name| name == "raster" || name == "RGBA") => Err("DataFilter removed the raster".into()),
            NodeOp::ParticleEmit { .. } => {
                let mut result = Err("no raster input".into());
                for (index, source) in node.inputs.iter().enumerate() {
                    let Some(source) = source else { continue; };
                    let output = node.input_outputs.get(index).copied().unwrap_or(0);
                    let raster_capable = graph.node(*source).and_then(|producer| producer.outputs.get(output)).is_some_and(|port| matches!(port.kind, composition_core::OutputKind::Image | composition_core::OutputKind::RgbaImage));
                    if raster_capable {
                        if let Ok(size) = node_output_size(graph, *source, describe_reader, project, frame, context, seen) { result = Ok(size); break; }
                    }
                }
                result
            },
            NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. } | NodeOp::Point { .. } | NodeOp::DataFilter { .. } => {
                if let Some(source) = node.inputs.first().copied().flatten() { node_output_size(graph, source, describe_reader, project, frame, context, seen) } else { Err("no raster input".into()) }
            },
            NodeOp::DataMerge { .. } => {
                let mut result = Err("no raster in DataMerge".into());
                for source in node.inputs.iter().flatten() { if let Ok(size) = node_output_size(graph, *source, describe_reader, project, frame, context, seen) { result = Ok(size); } }
                result
            },
            NodeOp::Read { .. } => describe_reader(node_id),
            NodeOp::Container { .. } | NodeOp::ContainerInput { .. } => Ok(project),
            NodeOp::Solid { .. } | NodeOp::ImageInput | NodeOp::ExternalSource { .. } => Ok(project),
            NodeOp::Ofx { plugin_identifier, plugin_path, parameters, .. } => {
                let mut sizes = Vec::new();
                for (slot, input) in node.inputs.iter().enumerate() {
                    let size = if let Some(upstream) = input {
                        if node.input_outputs.get(slot).copied().unwrap_or(0) != 0 { return Err(format!("OFX {node_id} cannot resolve auxiliary input {slot}")); }
                        Some(node_output_size(graph, *upstream, describe_reader, project, frame, context, seen)?)
                    } else { None };
                    sizes.push(size);
                }
                let values = parameters.iter().map(|(name, value)| (name.clone(), Value::clone(value))).collect();
                let extent = describe_output(std::path::Path::new(plugin_path), plugin_identifier, &values, &sizes, project, frame)?;
                Ok(extent.dimensions)
            },
            _ => Err(format!("node {node_id} has no inherited raster size")),
        }
    })();
    seen.remove(&node_id);
    result
}

fn output_size(graph: &Graph, output: NodeId, source: &dyn ExternalSource, settings: &ProjectSettings, frame: i32) -> Result<[u32; 2], String> {
    node_output_size(graph, output, &|id| source.describe_raster(id)?.and_then(|format| format.dimensions).ok_or_else(|| format!("Reader {id} did not declare raster dimensions")), [settings.width, settings.height], frame, &context_for(graph, settings, frame)?, &mut HashSet::new())
}

fn context_for(graph: &Graph, _settings: &ProjectSettings, frame: i32) -> Result<composition_core::ContextNode, String> {
    if let Some(context) = graph.context_override() { return Ok(context.clone()); }
    composition_core::ContextNode::new(frame, f64::from(frame), graph.context_fields().clone())
}

fn file_source(graph: &Graph, settings: &ProjectSettings, frame: i32) -> Result<FileSource, String> {
    Ok(FileSource::new(Arc::new(graph.resolved_reader_snapshot(frame, &context_for(graph, settings, frame)?)?)))
}

pub fn raster_dimensions(graph: &Graph, settings: &ProjectSettings, node: NodeId, frame: i32) -> Result<[u32; 2], String> {
    let source = file_source(graph, settings, frame)?;
    output_size(graph, node, &source, settings, frame)
}

pub fn prepare(graph: &Graph, settings: &ProjectSettings, output: NodeId, frame: i32) -> Result<(Arc<PreparedGraph>, Arc<dyn ExternalSource>), String> {
    let source: Arc<dyn ExternalSource> = Arc::new(file_source(graph, settings, frame)?);
    let [width, height] = output_size(graph, output, source.as_ref(), settings, frame)?;
    let mut render = RenderSettings::for_output(output, width, height);
    render.frame = frame;
    render.first_frame = settings.first_frame.min(frame);
    render.last_frame = settings.last_frame.max(frame);
    render.frame_rate = settings.frame_rate;
    if let Some(writer) = connected_writer(graph, output) {
        if let NodeOp::Write { roi_rows, .. } = graph.resolved_operation(writer, frame, &context_for(graph, settings, frame)?)? { render.stripe_rows = roi_rows.clamp(1, 256); }
    }
    let prepared = Arc::new(PreparedGraph::new(graph.clone(), render)?);
    Ok((prepared, source))
}

pub fn executor(graph: &Graph, settings: &ProjectSettings, output: NodeId, frame: i32, context: ExecutionContext) -> Result<(Arc<PacketExecutor>, Arc<PreparedGraph>), String> {
    let (prepared, source) = prepare(graph, settings, output, frame)?;
    let executor = Arc::new(PacketExecutor::with_context(Arc::clone(&prepared), source, context)?);
    Ok((executor, prepared))
}

pub fn data_executor(graph: &Graph, settings: &ProjectSettings, output: NodeId, frame: i32, context: ExecutionContext) -> Result<Arc<PacketExecutor>, String> {
    let source: Arc<dyn ExternalSource> = Arc::new(file_source(graph, settings, frame)?);
    let mut render = RenderSettings::for_output(output, settings.width, settings.height);
    render.frame = frame;
    render.first_frame = settings.first_frame.min(frame);
    render.last_frame = settings.last_frame.max(frame);
    render.frame_rate = settings.frame_rate;
    let prepared = Arc::new(PreparedGraph::new(graph.clone(), render)?);
    Ok(Arc::new(PacketExecutor::with_context(prepared, source, context)?))
}

pub fn display_with_area(executor: &PacketExecutor, graph: &Graph, output: NodeId, frame: i32, prepared: &PreparedGraph) -> Result<(Arc<Frame>, [u32; 4]), String> {
    let region = Region { x: 0, y: 0, width: prepared.render.width, height: prepared.render.height };
    graph.node(output).ok_or_else(|| format!("missing output {output}"))?;
    let (pixels, crop) = executor.render_raster_frame(output, 0, frame, region, false)?;
    if let Some([left, top, right, bottom]) = crop {
        if right > region.width || bottom > region.height || left >= right || top >= bottom { return Err("Viewer crop bounds exceed rendered image".into()); }
        let mut cropped_pixels = Vec::with_capacity((right - left) as usize * (bottom - top) as usize);
        for y in top..bottom {
            let start = y as usize * region.width as usize + left as usize;
            cropped_pixels.extend_from_slice(&pixels[start..start + (right - left) as usize]);
        }
        return Ok((Arc::new(Frame { width: right - left, height: bottom - top, pixels: cropped_pixels }), [left, top, right, bottom]));
    }
    Ok((Arc::new(Frame { width: region.width, height: region.height, pixels }), [0, 0, region.width, region.height]))
}

pub fn display(executor: &PacketExecutor, graph: &Graph, output: NodeId, frame: i32, prepared: &PreparedGraph) -> Result<Arc<Frame>, String> {
    display_with_area(executor, graph, output, frame, prepared).map(|(frame, _)| frame)
}

pub fn render_to_disk(executor: &PacketExecutor, prepared: &PreparedGraph, writer: NodeId, frame: i32) -> Result<usize, String> {
    let sink = FileSink::new(prepared);
    executor.write_frame_at(writer, frame, &sink)
}

pub struct MemoryRender {
    pub bands: usize,
    pub image: Option<EncodedFrame>,
}

pub fn render_to_memory(executor: &PacketExecutor, prepared: &PreparedGraph, writer: NodeId, frame: i32) -> Result<MemoryRender, String> {
    let sink = MemorySink::new(prepared);
    let bands = executor.write_memory_frame_at(writer, frame, &sink)?;
    let image = sink.take(writer, frame);
    if bands > 0 && image.is_none() { return Err(format!("memory Writer {writer} did not complete an image")); }
    Ok(MemoryRender { bands, image })
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{BoundaryMode, RasterFormat};

    fn assert_rgba_close(actual: [f32; 4], expected: [f32; 4]) {
        for (channel, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
            assert!((actual - expected).abs() <= 1.0e-6, "channel {channel}: {actual} != {expected}");
        }
    }

    fn assert_resized_solid_png(image: &image::RgbaImage, rgb: [u8; 3]) {
        assert_eq!(image.dimensions(), (4, 3));
        let expected_alpha = [[159_u8, 213, 213, 159], [191, 255, 255, 191], [159, 213, 213, 159]];
        for (y, row) in expected_alpha.iter().enumerate() {
            for (x, alpha) in row.iter().copied().enumerate() {
                let actual = image.get_pixel(x as u32, y as u32).0;
                assert_eq!([actual[0], actual[1], actual[2]], rgb);
                if alpha == 213 {
                    assert!((212..=213).contains(&actual[3]), "alpha at ({x}, {y}): {}", actual[3]);
                } else {
                    assert_eq!(actual[3], alpha, "alpha at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn particle_curve_emission_is_visible_at_project_canvas_size() {
        use composition_core::{ParticleEmitterSource, PolyVertex};
        let mut graph = Graph::new();
        let mut curve_op = NodeOp::poly_curve_default();
        if let NodeOp::PolyCurve { curve, .. } = &mut curve_op {
            curve.name = "Curve".into();
            curve.vertices = vec![
                PolyVertex::new([100.0, 100.0]),
                PolyVertex::new([220.0, 100.0]),
                PolyVertex::new([220.0, 200.0]),
                PolyVertex::new([100.0, 200.0]),
            ];
            curve.closed = true;
        }
        let curve = graph.add(curve_op, "PolyCurve").unwrap();
        let mut emitter_op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, source_name, rate, .. } = &mut emitter_op {
            *source = ParticleEmitterSource::Curve;
            *source_name = "Curve".into();
            *rate = 16;
        }
        let emitter = graph.add(emitter_op, "Particle Emit").unwrap();
        graph.connect_output(curve, 1, emitter, 1).unwrap();
        let mut render_op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { fallback_width, fallback_height, .. } = &mut render_op { *fallback_width = 640; *fallback_height = 360; }
        let renderer = graph.add(render_op, "Particle Render").unwrap();
        graph.connect(emitter, renderer, 0).unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(renderer, viewer, 0).unwrap();
        let settings = ProjectSettings { width: 640, height: 360, ..Default::default() };
        assert_eq!(raster_dimensions(&graph, &settings, renderer, 1).unwrap(), [640, 360]);
        assert_eq!(raster_dimensions(&graph, &settings, viewer, 1).unwrap(), [640, 360]);
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        let packet = executor.request_data_frame(emitter, 0, 1).unwrap();
        let particles = packet.particles().expect("particle emitter must produce particle data");
        assert_eq!(particles.name, "Particle Emit");
        assert_eq!(particles.particles.len(), 16);
        let frame = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((frame.width, frame.height), (640, 360));
        assert!(frame.pixels.iter().any(|pixel| pixel.rgba[3] > 0.0), "emitted particles must be visible on Viewer");
    }

    #[test]
    fn particle_feedback_branch_does_not_leak_metadata_roi_to_viewer() {
        use composition_core::{MergeFormatSource, MergeOperation, ParticleEmitterSource, ParticleRenderMode};
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 64, height: 48 }, "Fallback background").unwrap();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, speed, size, rate, .. } = &mut op {
            *source = ParticleEmitterSource::Point;
            *speed = 0.0;
            *size = 5.0;
            *rate = 10;
        }
        let emitter = graph.add(op, "Particle Emit").unwrap();
        graph.connect(background, emitter, 0).unwrap();
        let sim = graph.add(NodeOp::ParticleSimulate { time_step: 1.0, substeps: 1, acceleration: [0.0, 0.0] }, "Particle Simulate").unwrap();
        graph.connect(emitter, sim, 0).unwrap();
        let transient = graph.add(NodeOp::Merge { operation: MergeOperation::Transient, mix: 1.0, format_source: MergeFormatSource::B, swap: false }, "Transient").unwrap();
        graph.connect(sim, transient, 0).unwrap();
        graph.connect(background, transient, 1).unwrap();
        let mut render_op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { mode, .. } = &mut render_op { *mode = ParticleRenderMode::Circles; }
        let render = graph.add(render_op, "Particle Render").unwrap();
        graph.connect(transient, render, 0).unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(render, viewer, 0).unwrap();
        let settings = ProjectSettings { width: 64, height: 48, ..Default::default() };
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        let packet = executor.request_data_frame(sim, 0, 1).unwrap();
        assert_eq!(packet.particles().unwrap().particles.len(), 10);
        assert!(packet.channel(RASTER_CHANNEL).is_some(), "simulate must preserve upstream raster");
        let frame = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((frame.width, frame.height), (64, 48));
        assert!(frame.pixels.iter().any(|pixel| pixel.rgba[3] > 0.0));
    }

    #[test]
    fn particle_render_uses_fallback_size_when_particle_source_has_no_raster() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Particles").unwrap();
        let render = graph.add(NodeOp::particle_render_default(), "Particle Render").unwrap();
        graph.connect(emitter, render, 0).unwrap();
        let settings = ProjectSettings { width: 320, height: 240, ..Default::default() };
        assert_eq!(raster_dimensions(&graph, &settings, render, 1).unwrap(), [1920, 1080]);
    }

    #[test]
    fn particle_render_uses_connected_background_or_explicit_transparent_fallback() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Particles").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 80, height: 45 }, "Background").unwrap();
        let mut render_op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { fallback_width, fallback_height, .. } = &mut render_op {
            *fallback_width = 120;
            *fallback_height = 75;
        }
        let render = graph.add(render_op, "Particle Render").unwrap();
        graph.connect(emitter, render, 0).unwrap();
        graph.connect(background, render, 1).unwrap();
        let settings = ProjectSettings { width: 320, height: 240, ..Default::default() };
        assert_eq!(raster_dimensions(&graph, &settings, render, 1).unwrap(), [80, 45]);
        let mut transparent_op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { apply_to_input, fallback_width, fallback_height, .. } = &mut transparent_op {
            *apply_to_input = false;
            *fallback_width = 120;
            *fallback_height = 75;
        }
        graph.set_op(render, transparent_op).unwrap();
        assert_eq!(raster_dimensions(&graph, &settings, render, 1).unwrap(), [120, 75]);
    }

    #[test]
    fn raster_fx_nodes_inherit_actual_input_dimensions() {
        let operations = [
            ("ChannelShuffle", NodeOp::channel_shuffle_default()),
            ("AlphaMult", NodeOp::alpha_mult_default()),
            ("Flip", NodeOp::Flip { horizontal: true, vertical: false }),
            ("4Points", NodeOp::four_points_default()),
            ("Symmetry", NodeOp::symmetry_default()),
            ("Line", NodeOp::line_default()),
        ];
        let settings = ProjectSettings { width: 640, height: 360, ..Default::default() };
        for (name, operation) in operations {
            let mut graph = Graph::new();
            let background = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 80, height: 48 }, "Background").unwrap();
            let effect = graph.add(operation, name).unwrap();
            let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
            graph.connect(background, effect, 0).unwrap();
            graph.connect(effect, viewer, 0).unwrap();
            assert_eq!(raster_dimensions(&graph, &settings, effect, 1).unwrap(), [80, 48], "effect: {name}");
            assert_eq!(raster_dimensions(&graph, &settings, viewer, 1).unwrap(), [80, 48], "viewer: {name}");
            let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
            let frame = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
            assert_eq!((frame.width, frame.height), (80, 48), "render: {name}");
        }
    }

    #[test]
    fn line_draws_over_background_through_runtime_viewer() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 64, height: 48 }, "Background").unwrap();
        let mut operation = NodeOp::line_default();
        if let NodeOp::Line { first, second, width, .. } = &mut operation {
            *first = [8.0, 24.0];
            *second = [56.0, 24.0];
            *width = 10.0;
        }
        let line = graph.add(operation, "Line").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(background, line, 0).unwrap();
        graph.connect(line, viewer, 0).unwrap();
        let settings = ProjectSettings { width: 640, height: 360, ..Default::default() };
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        let frame = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((frame.width, frame.height), (64, 48));
        let stroke = frame.pixel(32, 24).unwrap().straight();
        assert!(stroke[0] > 0.98 && stroke[1] > 0.98 && stroke[2] > 0.98 && stroke[3] > 0.98, "Line missing from actual Viewer: {stroke:?}");
        let outside = frame.pixel(32, 4).unwrap().straight();
        assert!(outside[0] > 0.98 && outside[1] < 0.01 && outside[2] < 0.01 && outside[3] > 0.98, "Line unexpectedly replaced the background: {outside:?}");
    }

    #[test]
    fn pan_input_size_is_independent_of_writer_output_size() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 0.0, 1.0], width: 640, height: 360 }, "Input").unwrap();
        let pan = graph.add(NodeOp::pan_default(), "Pan").unwrap();
        let writer = graph.add(NodeOp::Write { filename: "unused.png".into(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([1920, 1080]))), force_resolution: true, roi_rows: 16, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Writer").unwrap();
        graph.connect(input, pan, 0).unwrap();
        graph.connect(pan, writer, 0).unwrap();
        let settings = ProjectSettings::default();
        assert_eq!(raster_dimensions(&graph, &settings, input, 1).unwrap(), [640, 360]);
        assert_eq!(raster_dimensions(&graph, &settings, pan, 1).unwrap(), [640, 360]);
        assert_eq!(raster_dimensions(&graph, &settings, writer, 1).unwrap(), [1920, 1080]);
    }

    #[test]
    fn png_reader_native_resolution_writer_uses_requested_resolution_and_notifies_viewer() {
        let temp = std::env::temp_dir();
        let token = format!("composecraft-pull-{}-{}", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns);
        let input = temp.join(format!("{token}-source.png"));
        let output = temp.join(format!("{token}-result.png"));
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        image.save(&input).unwrap();
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: input.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let write = graph.add(NodeOp::Write { filename: output.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([4, 3]))), force_resolution: true, roi_rows: 1, delay: 0 , border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(read, write, 0).unwrap();
        graph.connect(write, viewer, 0).unwrap();
        let settings = ProjectSettings::default();
        let (reader_executor, reader_prepared) = executor(&graph, &settings, read, 1, ExecutionContext::Preview).unwrap();
        let source_image = display(reader_executor.as_ref(), &graph, read, 1, reader_prepared.as_ref()).unwrap();
        assert_eq!((source_image.width, source_image.height), (2, 2));
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::DiskExport).unwrap();
        let subscription = executor.subscribe_viewer(viewer).unwrap();
        let initial = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((initial.width, initial.height), (4, 3));
        assert_eq!(initial.pixels[0].straight(), [0.0, 0.0, 0.0, 1.0]);
        let sink = FileSink::new(prepared.as_ref());
        let stripe = Region { x: 0, y: 0, width: 4, height: 1 };
        assert!(executor.write_region_frame(write, 1, stripe, &sink).unwrap());
        assert!(subscription.try_recv().is_ok());
        assert!(!output.exists());
        let progress = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_rgba_close(progress.pixels[0].rgba, [0.625, 0.0, 0.0, 0.625]);
        assert_rgba_close(progress.pixels[0].straight(), [1.0, 0.0, 0.0, 0.625]);
        assert_rgba_close(progress.pixels[2].straight(), [1.0, 0.0, 0.0, 5.0 / 6.0]);
        assert_eq!(progress.pixels[4].straight(), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(executor.write_frame_at(write, 1, &sink).unwrap(), 3);
        assert!(output.exists());
        let saved = image::open(&output).unwrap().into_rgba8();
        assert_eq!((saved.width(), saved.height()), (4, 3));
        assert_resized_solid_png(&saved, [255, 0, 0]);
        std::fs::remove_file(&input).unwrap();
        std::fs::remove_file(&output).unwrap();
    }

    #[test]
    fn invert_exposure_use_pull_roi_preserve_alpha_and_notify_writer_viewer() {
        let temp = std::env::temp_dir();
        let token = format!("composecraft-color-pull-{}-{}", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns);
        let input = temp.join(format!("{token}-source.png"));
        let output = temp.join(format!("{token}-result.png"));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])).save(&input).unwrap();
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: input.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let invert = graph.add(NodeOp::Invert, "Invert").unwrap();
        let exposure = graph.add(NodeOp::Exposure { stops: 1.0 }, "Exposure").unwrap();
        let write = graph.add(NodeOp::Write { filename: output.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([4, 3]))), force_resolution: true, roi_rows: 1, delay: 0 , border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(read, invert, 0).unwrap();
        graph.connect(invert, exposure, 0).unwrap();
        graph.connect(exposure, write, 0).unwrap();
        graph.connect(write, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());
        let settings = ProjectSettings::default();
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::DiskExport).unwrap();
        let region = Region { x: 0, y: 0, width: 2, height: 1 };
        let packet = executor.request_native_frame(exposure, 0, 1, region).unwrap();
        let pixel = packet.raster(RASTER_CHANNEL).unwrap().pixels[0];
        assert_eq!(pixel.rgba, [0.0, 2.0, 2.0, 1.0]);
        assert!(packet.dirty().is_some());
        let viewer_subscription = executor.subscribe_viewer(viewer).unwrap();
        let initial = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((initial.width, initial.height), (4, 3));
        assert_eq!(initial.pixels[0].straight(), [0.0, 0.0, 0.0, 1.0]);
        let sink = FileSink::new(prepared.as_ref());
        let stripe = Region { x: 0, y: 0, width: 4, height: 1 };
        executor.write_region_frame(write, 1, stripe, &sink).unwrap();
        assert!(viewer_subscription.try_recv().is_ok());
        let progress = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_rgba_close(progress.pixels[0].rgba, [0.0, 1.25, 1.25, 0.625]);
        assert_rgba_close(progress.pixels[0].straight(), [0.0, 2.0, 2.0, 0.625]);
        assert_rgba_close(progress.pixels[2].straight(), [0.0, 2.0, 2.0, 5.0 / 6.0]);
        assert_eq!(progress.pixels[4].straight(), [0.0, 0.0, 0.0, 1.0]);
        assert!(!output.exists());
        assert_eq!(executor.write_frame_at(write, 1, &sink).unwrap(), 3);
        let saved = image::open(&output).unwrap().to_rgba8();
        assert_eq!((saved.width(), saved.height()), (4, 3));
        assert_resized_solid_png(&saved, [0, 255, 255]);
        std::fs::remove_file(&input).unwrap();
        std::fs::remove_file(&output).unwrap();
    }

    #[test]
    fn memory_writer_matches_file_pixels_without_creating_an_output_path() {
        let token = format!("compositor-memory-writer-{}-{}", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns);
        let directory = std::env::temp_dir().join(token);
        let settings = ProjectSettings::default();
        for extension in ["png", "jpg", "tiff"] {
            let output_directory = directory.join(extension);
            let path = output_directory.join(format!("render.####.{extension}"));
            let mut graph = Graph::new();
            let input = graph.add(NodeOp::Background { rgba: [0.25, 0.5, 0.75, 1.0], width: 7, height: 5 }, "Background").unwrap();
            let writer = graph.add(NodeOp::Write { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 4, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([7, 5]))), force_resolution: true, roi_rows: 2, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear, renderable: true }, "Writer").unwrap();
            graph.connect(input, writer, 0).unwrap();
            let (memory_executor, prepared) = executor(&graph, &settings, writer, 2, ExecutionContext::MemoryExport).unwrap();
            let memory = render_to_memory(memory_executor.as_ref(), prepared.as_ref(), writer, 2).unwrap();
            assert_eq!(memory.bands, 3);
            let image = memory.image.unwrap();
            assert_eq!([image.width, image.height], [7, 5]);
            assert!(!image.bytes.is_empty());
            assert!(!output_directory.exists(), "MemoryExport must not create an output directory or a file for {extension}");
            let (disk_executor, prepared) = executor(&graph, &settings, writer, 2, ExecutionContext::DiskExport).unwrap();
            assert_eq!(render_to_disk(disk_executor.as_ref(), prepared.as_ref(), writer, 2).unwrap(), memory.bands);
            let filename = output_directory.join(format!("render.0002.{extension}"));
            let from_memory = image::load_from_memory(&image.bytes).unwrap().to_rgba8();
            let from_disk = image::open(&filename).unwrap().to_rgba8();
            assert_eq!(from_memory.dimensions(), from_disk.dimensions());
            assert_eq!(from_memory.into_raw(), from_disk.into_raw());
            std::fs::remove_file(filename).unwrap();
            std::fs::remove_dir(output_directory).unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn memory_writer_rejects_disk_executor_and_file_writer_rejects_memory_executor() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::Background { rgba: [0.0, 0.5, 1.0, 1.0], width: 3, height: 2 }, "Background").unwrap();
        let writer = graph.add(NodeOp::Write { filename: "virtual.png".into(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([3, 2]))), force_resolution: true, roi_rows: 1, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear, renderable: true }, "Writer").unwrap();
        graph.connect(input, writer, 0).unwrap();
        let (disk, prepared) = executor(&graph, &ProjectSettings::default(), writer, 1, ExecutionContext::DiskExport).unwrap();
        assert!(render_to_memory(disk.as_ref(), prepared.as_ref(), writer, 1).is_err());
        let (memory, prepared) = executor(&graph, &ProjectSettings::default(), writer, 1, ExecutionContext::MemoryExport).unwrap();
        assert!(render_to_disk(memory.as_ref(), prepared.as_ref(), writer, 1).is_err());
    }

    #[test]
    fn writer_dimensions_override_project_and_reader_dimensions() {
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: "image.png".into(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Reader").unwrap();
        let write = graph.add(NodeOp::Write { filename: "output.jpg".into(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([1920, 1080]))), force_resolution: true, roi_rows: 16, delay: 0 , border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Writer").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(read, write, 0).unwrap();
        graph.connect(write, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());
        assert_eq!(connected_writer(&graph, viewer), Some(write));
        let settings = ProjectSettings::default();
        assert_eq!(raster_dimensions(&graph, &settings, viewer, 1).unwrap(), [1920, 1080]);
        assert!(raster_dimensions(&graph, &settings, 999, 1).is_err());
    }


    #[test]
    fn writer_switches_between_forced_size_and_input_raster_info() {
        let token = format!("composecraft-writer-info-{}-{}", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns);
        let temp = std::env::temp_dir();
        let input = temp.join(format!("{token}-source.png"));
        let output = temp.join(format!("{token}-output.png"));
        image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255])).save(&input).unwrap();
        let settings = ProjectSettings::default();
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: input.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let write = graph.add(NodeOp::Write { filename: output.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: Some(RasterFormat::rgba32f(Some([6, 4]))), force_resolution: false, roi_rows: 1, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(reader, write, 0).unwrap();
        graph.connect(write, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());

        let (preview_executor, preview_graph) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([preview_graph.render.width, preview_graph.render.height], [3, 2]);
        let source_packet = preview_executor.request_frame(reader, 0, 1, Region { x: 0, y: 0, width: 1, height: 1 }).unwrap();
        assert_eq!(source_packet.raster_info().and_then(|info| info.format.dimensions), Some([3, 2]));
        let declared = preview_executor.output_descriptions(write).unwrap();
        let declared_size = declared[0].channels.iter().find_map(|channel| match &channel.contract {
            composition_node_api::ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions,
            _ => None,
        });
        assert_eq!(declared_size, Some([3, 2]));
        let preview = display(preview_executor.as_ref(), &graph, viewer, 1, preview_graph.as_ref()).unwrap();
        assert_eq!((preview.width, preview.height), (3, 2));

        let (disk_executor, disk_graph) = executor(&graph, &settings, viewer, 1, ExecutionContext::DiskExport).unwrap();
        assert_eq!(render_to_disk(disk_executor.as_ref(), disk_graph.as_ref(), write, 1).unwrap(), 2);
        let saved = image::open(&output).unwrap();
        assert_eq!((saved.width(), saved.height()), (3, 2));
        std::fs::remove_file(&output).unwrap();

        let mut forced = graph.node(write).unwrap().op.clone();
        if let NodeOp::Write { force_resolution, .. } = &mut forced { *force_resolution = true; }
        graph.set_op(write, forced).unwrap();
        let (forced_executor, forced_graph) = executor(&graph, &settings, viewer, 1, ExecutionContext::DiskExport).unwrap();
        assert_eq!([forced_graph.render.width, forced_graph.render.height], [6, 4]);
        assert_eq!(render_to_disk(forced_executor.as_ref(), forced_graph.as_ref(), write, 1).unwrap(), 4);
        let saved = image::open(&output).unwrap();
        assert_eq!((saved.width(), saved.height()), (6, 4));
        std::fs::remove_file(&input).unwrap();
        std::fs::remove_file(&output).unwrap();
    }

    #[test]
    fn fit_resamples_source_roi_and_honors_second_raster_dimensions() {
        use composition_core::{FitAlign, FitBorderMode, FitMode, InterpolationMode};
        let temp = std::env::temp_dir();
        let filename = temp.join(format!("composecraft-fit-test-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])).save(&filename).unwrap();
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: filename.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let fit = graph.add(NodeOp::Fit { mode: FitMode::Fit, align: FitAlign::Center, border: FitBorderMode::Color, bgcolor: [0.0; 4], interpolation: InterpolationMode::NearestPoint, width: 4, height: 2 }, "Fit").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(read, fit, 0).unwrap();
        graph.connect(fit, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());
        let settings = ProjectSettings::default();
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        let image = display(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!((image.width, image.height), (4, 2));
        assert_eq!(image.pixels[0].rgba, [0.0; 4]);
        assert_eq!(image.pixels[1].straight(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(image.pixels[2].straight(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(image.pixels[3].rgba, [0.0; 4]);
        let roi = Region { x: 1, y: 1, width: 2, height: 1 };
        let packet = executor.request_frame(fit, 0, 1, roi).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().region, roi);
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels.len(), 2);
        assert!(packet.dirty().is_some());
        let target = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 3, height: 5 }, "Target").unwrap();
        graph.connect(target, fit, 1).unwrap();
        let (resized_executor, prepared) = self::executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [3, 5]);
        let packet = resized_executor.request_frame(fit, 0, 1, Region { x: 0, y: 0, width: 3, height: 1 }).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels.len(), 3);
        std::fs::remove_file(filename).unwrap();
    }

    #[test]
    fn fit_serialization_has_backward_compatible_interpolation_default() {
        use composition_core::InterpolationMode;
        let value = serde_json::json!({ "kind": "fit", "mode": "fit", "align": "center", "border": "color", "width": 1920, "height": 1080 });
        let op: NodeOp = serde_json::from_value(value).unwrap();
        assert!(matches!(op, NodeOp::Fit { interpolation: InterpolationMode::Bilinear, .. }));
    }

    #[test]
    fn pan_keeps_source_dimensions_and_moves_raster_without_writing_files() {
        let temp = std::env::temp_dir();
        let filename = temp.join(format!("composecraft-pan-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns));
        let mut pixels = image::RgbaImage::from_pixel(3, 2, image::Rgba([0, 0, 0, 0]));
        pixels.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        pixels.save(&filename).unwrap();
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: filename.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let pan = graph.add(NodeOp::Pan { zoom_origin: [0.0, 0.0], zoom: 1.0, zoom_neutral: 1.0, move_by: [1.0, 0.0], targets: composition_core::TransformTargets::default() }, "Pan").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(reader, pan, 0).unwrap();
        graph.connect(pan, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());
        let (executor, prepared) = executor(&graph, &ProjectSettings::default(), viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [3, 2]);
        let full = executor.request_native_frame(pan, 0, 1, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        let info = full.raster_info().unwrap();
        assert_eq!(info.format.dimensions, Some([3, 2]));
        assert_eq!(info.crop_bounds, None);
        assert_eq!(full.channel_transform(RASTER_CHANNEL).unwrap()[0][2], 1.0);
        let raster = full.raster(RASTER_CHANNEL).unwrap();
        assert_eq!(raster.pixels[0].rgba, [1.0, 0.0, 0.0, 1.0]);
        let (image, area) = display_with_area(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!(area, [0, 0, 3, 2]);
        assert_eq!((image.width, image.height), (3, 2));
        assert_eq!(image.pixels[0].rgba, [0.0; 4]);
        assert_eq!(image.pixels[1].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(image.pixels[2].rgba, [0.0; 4]);
        let packet = executor.request_native_frame(pan, 0, 1, Region { x: 1, y: 0, width: 1, height: 1 }).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels.len(), 1);
        assert_eq!(packet.raster_info().unwrap().format.dimensions, Some([3, 2]));
        assert_eq!(packet.channel_transform(RASTER_CHANNEL).unwrap()[0][2], 1.0);
        std::fs::remove_file(filename).unwrap();
    }

    #[test]
    fn pull_feedback_inherits_fallback_resolution_instead_of_project_resolution() {
        let mut graph = Graph::new();
        let fallback = graph.add(NodeOp::Background { rgba: [0.25, 0.5, 0.75, 1.0], width: 192, height: 108 }, "Fallback").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "History".into(), offset: 1 }, "Pull").unwrap();
        let invert = graph.add(NodeOp::Invert, "Invert").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "History").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 1.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Transient").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(pull, invert, 0).unwrap();
        graph.connect(invert, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.connect(invert, merge, 0).unwrap();
        graph.connect(push, merge, 1).unwrap();
        graph.connect(merge, viewer, 0).unwrap();
        graph.validate().unwrap();
        let settings = ProjectSettings { width: 64, height: 36, ..ProjectSettings::default() };
        let (fallback_prepared, _) = prepare(&graph, &settings, push, 1).unwrap();
        assert_eq!([fallback_prepared.render.width, fallback_prepared.render.height], [192, 108]);
        let (prepared, _) = prepare(&graph, &settings, viewer, 2).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [192, 108]);
    }

    #[test]
    fn background_and_checkerboard_are_supported_in_pull_pipeline() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 0.5], width: 1280, height: 720 }, "Background").unwrap();
        let checker = graph.add(NodeOp::Checkerboard { color_a: [0.0, 0.0, 0.0, 0.0], color_b: [1.0, 1.0, 1.0, 1.0], cell_size: 8.0, width: 640, height: 360 }, "Checker").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(background, checker, 0).unwrap();
        graph.connect(checker, viewer, 0).unwrap();
        assert!(prepare(&graph, &ProjectSettings::default(), viewer, 1).is_ok());
        let source: Arc<dyn ExternalSource> = Arc::new(file_source(&graph, &ProjectSettings::default(), 1).unwrap());
        assert_eq!(output_size(&graph, viewer, source.as_ref(), &ProjectSettings::default(), 1).unwrap(), [1280, 720]);

        let mut graph2 = Graph::new();
        let checker2 = graph2.add(NodeOp::Checkerboard { color_a: [0.0, 0.0, 0.0, 1.0], color_b: [1.0, 1.0, 1.0, 1.0], cell_size: 16.0, width: 1920, height: 1080 }, "Checker").unwrap();
        let viewer2 = graph2.add(NodeOp::Viewer, "Viewer").unwrap();
        graph2.connect(checker2, viewer2, 0).unwrap();
        let source2: Arc<dyn ExternalSource> = Arc::new(FileSource::new(Arc::new(graph2.clone())));
        assert_eq!(output_size(&graph2, viewer2, source2.as_ref(), &ProjectSettings::default(), 1).unwrap(), [1920, 1080]);
    }

    #[test]
    fn pull_feedback_transient_renders_on_the_fallback_canvas() {
        let mut graph = Graph::new();
        let fallback = graph.add(NodeOp::Background { rgba: [0.25, 0.5, 0.75, 1.0], width: 192, height: 108 }, "Fallback canvas").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Temporal feedback".into(), offset: 1 }, "Pull").unwrap();
        let invert = graph.add(NodeOp::Invert, "Invert").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "Temporal feedback").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 0.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Merge").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(pull, invert, 0).unwrap();
        graph.connect(invert, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.connect(invert, merge, 0).unwrap();
        graph.connect(push, merge, 1).unwrap();
        graph.connect(merge, viewer, 0).unwrap();
        let settings = ProjectSettings { width: 64, height: 36, ..ProjectSettings::default() };
        let (executor, prepared) = executor(&graph, &settings, viewer, 2, ExecutionContext::Preview).unwrap();
        let (frame, area) = display_with_area(executor.as_ref(), &graph, viewer, 2, prepared.as_ref()).unwrap();
        assert_eq!([frame.width, frame.height], [192, 108]);
        assert_eq!(area, [0, 0, 192, 108]);
        assert_eq!(frame.pixels[0].rgba, [0.75, 0.5, 0.25, 1.0]);
    }

    #[test]
    fn transient_b_runs_push_and_pull_can_read_the_cached_frame() {
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Background { rgba: [0.2, 0.4, 0.6, 1.0], width: 4, height: 3 }, "A").unwrap();
        let b = graph.add(NodeOp::Background { rgba: [0.8, 0.1, 0.2, 1.0], width: 4, height: 3 }, "B").unwrap();
        let push = graph.add(NodeOp::push_default(), "Temporal B").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 0.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Merge").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Temporal B".into(), offset: 1 }, "Pull").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(b, push, 0).unwrap();
        graph.connect(a, merge, 0).unwrap();
        graph.connect(push, merge, 1).unwrap();
        graph.connect(merge, viewer, 0).unwrap();
        let (executor, _) = executor(&graph, &ProjectSettings::default(), viewer, 12, ExecutionContext::Preview).unwrap();
        let roi = Region { x: 0, y: 0, width: 4, height: 3 };
        let passed = executor.request_frame(merge, 0, 12, roi).unwrap();
        assert_eq!(passed.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.2, 0.4, 0.6, 1.0]);
        let cached = executor.request_frame(pull, 0, 13, roi).unwrap();
        assert_eq!(cached.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.8, 0.1, 0.2, 1.0]);
    }

    #[test]
    fn transient_merge_uses_a_size_and_pixels_even_when_b_is_smaller() {
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Background { rgba: [0.25, 0.5, 0.75, 1.0], width: 5, height: 3 }, "A").unwrap();
        let b = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 2, height: 2 }, "B").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 0.0, format_source: composition_core::MergeFormatSource::B, swap: true }, "Merge").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(a, merge, 0).unwrap();
        graph.connect(b, merge, 1).unwrap();
        graph.connect(merge, viewer, 0).unwrap();
        let settings = ProjectSettings::default();
        let (executor, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [5, 3]);
        let output = executor.request_frame(merge, 0, 1, Region { x: 0, y: 0, width: 5, height: 3 }).unwrap();
        assert_eq!(output.raster_info().unwrap().format.dimensions, Some([5, 3]));
        for pixel in output.raster(RASTER_CHANNEL).unwrap().pixels.iter() { assert_eq!(pixel.rgba, [0.25, 0.5, 0.75, 1.0]); }
    }

    #[test]
    fn merge_format_source_changes_canvas_without_resampling_inputs() {
        use composition_core::{MergeFormatSource, MergeOperation};
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 0.5], width: 3, height: 2 }, "A").unwrap();
        let grade = graph.add(NodeOp::grade_default(), "Grade").unwrap();
        let correct = graph.add(NodeOp::color_correct_default(), "ColorCorrect").unwrap();
        let b = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 1.0, 1.0], width: 1, height: 1 }, "B").unwrap();
        let merge = graph.add(NodeOp::merge_default(), "Merge").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(a, grade, 0).unwrap();
        graph.connect(grade, correct, 0).unwrap();
        graph.connect(correct, merge, 0).unwrap();
        graph.connect(b, merge, 1).unwrap();
        graph.connect(merge, viewer, 0).unwrap();
        let settings = ProjectSettings::default();
        let (executor_b, prepared_b) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared_b.render.width, prepared_b.render.height], [1, 1]);
        let packet_b = executor_b.request_frame(merge, 0, 1, Region { x: 0, y: 0, width: 1, height: 1 }).unwrap();
        assert_eq!(packet_b.raster_info().unwrap().format.dimensions, Some([1, 1]));
        let color_b = packet_b.raster(RASTER_CHANNEL).unwrap().pixels[0];
        assert!((color_b.rgba[0] - 0.5).abs() < 0.00001);
        assert!((color_b.rgba[2] - 0.5).abs() < 0.00001);
        graph.set_op(merge, NodeOp::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: MergeFormatSource::A, swap: false }).unwrap();
        let (executor_a, prepared_a) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared_a.render.width, prepared_a.render.height], [3, 2]);
        let described = executor_a.output_descriptions(merge).unwrap();
        assert!(described[0].channels.iter().any(|channel| channel.name == composition_node_api::RASTER_INFO_CHANNEL));
        let packet_a = executor_a.request_frame(merge, 0, 1, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(packet_a.raster_info().unwrap().format.dimensions, Some([3, 2]));
        let pixels = &packet_a.raster(RASTER_CHANNEL).unwrap().pixels;
        assert!((pixels[0].rgba[0] - 0.5).abs() < 0.00001);
        assert!((pixels[0].rgba[2] - 0.5).abs() < 0.00001);
        assert!((pixels[5].rgba[0] - 0.5).abs() < 0.00001);
        assert!(pixels[5].rgba[2].abs() < 0.00001);
        assert!((pixels[5].rgba[3] - 0.5).abs() < 0.00001);
    }

    #[test]
    fn grade_and_color_correct_preserve_source_size_in_pull_pipeline() {
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Background { rgba: [0.4, 0.3, 0.2, 1.0], width: 5, height: 3 }, "Reader-like source").unwrap();
        let grade = graph.add(NodeOp::grade_default(), "Grade").unwrap();
        let color = graph.add(NodeOp::color_correct_default(), "ColorCorrect").unwrap();
        graph.connect(reader, grade, 0).unwrap();
        graph.connect(grade, color, 0).unwrap();
        let settings = ProjectSettings::default();
        let (executor, prepared) = executor(&graph, &settings, color, 1, ExecutionContext::Compute).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [5, 3]);
        let packet = executor.request_frame(color, 0, 1, Region { x: 2, y: 1, width: 2, height: 1 }).unwrap();
        assert_eq!(packet.raster_info().unwrap().format.dimensions, Some([5, 3]));
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().region, Region { x: 2, y: 1, width: 2, height: 1 });
        for pixel in packet.raster(RASTER_CHANNEL).unwrap().pixels.iter() {
            assert!((pixel.rgba[0] - 0.4).abs() < 0.00001);
            assert!((pixel.rgba[1] - 0.3).abs() < 0.00001);
            assert!((pixel.rgba[2] - 0.2).abs() < 0.00001);
        }
    }

}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn deferred_pan_crop_writer_preserves_output_extent() {
        let path = std::env::temp_dir().join(format!("composecraft-deferred-crop-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns));
        let mut graph=Graph::new();
        let background=graph.add(NodeOp::Background{rgba:[1.0,0.0,0.0,1.0],width:4,height:4},"Background").unwrap();
        let pan=graph.add(NodeOp::Pan{zoom_origin:[0.0,0.0],zoom:1.0,zoom_neutral:1.0,move_by:[1.0,0.0],targets:composition_core::TransformTargets::default()},"Pan").unwrap();
        let crop=graph.add(NodeOp::Crop{x:1,y:1,width:2,height:2},"Crop").unwrap();
        let writer=graph.add(NodeOp::Write{filename:path.to_string_lossy().into_owned(),first_frame:1,last_frame:1,frame_increment:1,format:None,force_resolution:true,roi_rows:1,delay:0,border:composition_core::FitBorderMode::Color,interpolation:composition_core::InterpolationMode::Bilinear,renderable:true},"Write").unwrap();
        graph.connect(background,pan,0).unwrap();graph.connect(pan,crop,0).unwrap();graph.connect(crop,writer,0).unwrap();
        let settings=ProjectSettings{width:4,height:4,..ProjectSettings::default()};
        let (exec,prepared)=executor(&graph,&settings,writer,1,ExecutionContext::DiskExport).unwrap();
        let sink=FileSink::new(prepared.as_ref());
        assert_eq!(exec.write_frame_at(writer,1,&sink).unwrap(),4);
        let image=image::open(&path).unwrap().to_rgba8();
        assert_eq!(image.dimensions(),(2,2));
        assert!(image.pixels().all(|p|p.0==[255,0,0,255]));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn crop_is_metadata_until_viewer_or_writer_consumes_it() {
        let path = std::env::temp_dir().join(format!("composecraft-crop-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns));
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [1.0, 0.2, 0.0, 1.0], width: 4, height: 4 }, "Background").unwrap();
        let crop = graph.add(NodeOp::Crop { x: 1, y: 1, width: 2, height: 2 }, "Crop").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let writer = graph.add(NodeOp::Write { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: None, force_resolution: true, roi_rows: 1, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        graph.connect(background, crop, 0).unwrap();
        graph.connect(crop, viewer, 0).unwrap();
        graph.connect(crop, writer, 0).unwrap();
        let settings = ProjectSettings::default();
        let (viewer_exec, prepared) = executor(&graph, &settings, viewer, 1, ExecutionContext::Preview).unwrap();
        let metadata = viewer_exec.request_frame(crop, 0, 1, Region { x: 0, y: 0, width: 1, height: 1 }).unwrap();
        assert_eq!(metadata.raster_info().unwrap().crop_bounds, Some([1, 1, 3, 3]));
        let original = viewer_exec.request_frame(crop, 0, 1, Region { x: 0, y: 0, width: 4, height: 4 }).unwrap();
        assert_eq!(original.raster(RASTER_CHANNEL).unwrap().pixels.len(), 16);
        let displayed = display(viewer_exec.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!([displayed.width, displayed.height], [2, 2]);
        assert_eq!(displayed.pixels.len(), 4);
        let (writer_exec, writer_prepared) = executor(&graph, &settings, writer, 1, ExecutionContext::DiskExport).unwrap();
        let sink = FileSink::new(writer_prepared.as_ref());
        assert_eq!(writer_exec.write_frame_at(writer, 1, &sink).unwrap(), 4);
        let image = image::open(&path).unwrap();
        assert_eq!([image.width(), image.height()], [2, 2]);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod viewer_crop_geometry_tests {
    use super::*;

    #[test]
    fn cropped_viewer_preserves_pixel_origin_and_output_extent() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.2, 0.4, 0.6, 1.0], width: 6, height: 5 }, "Background").unwrap();
        let crop = graph.add(NodeOp::Crop { x: 2, y: 1, width: 3, height: 2 }, "Crop").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(background, crop, 0).unwrap();
        graph.connect(crop, viewer, 0).unwrap();
        let (executor, prepared) = executor(&graph, &ProjectSettings::default(), viewer, 1, ExecutionContext::Preview).unwrap();
        let (frame, area) = display_with_area(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!(area, [2, 1, 5, 3]);
        assert_eq!([frame.width, frame.height], [3, 2]);
        assert_eq!(frame.pixels.len(), 6);
        let region = Region { x: 2, y: 1, width: 3, height: 2 };
        let upstream = executor.request_frame(background, 0, 1, region).unwrap();
        let expected = upstream.raster(RASTER_CHANNEL).unwrap().pixels.iter().map(|pixel| pixel.straight()).collect::<Vec<_>>();
        let actual = frame.pixels.iter().map(|pixel| pixel.straight()).collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }

    #[test]
    fn uncropped_viewer_reports_the_entire_source_area() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.2, 0.4, 0.6, 1.0], width: 6, height: 5 }, "Background").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(background, viewer, 0).unwrap();
        let (executor, prepared) = executor(&graph, &ProjectSettings::default(), viewer, 1, ExecutionContext::Preview).unwrap();
        let (frame, area) = display_with_area(executor.as_ref(), &graph, viewer, 1, prepared.as_ref()).unwrap();
        assert_eq!(area, [0, 0, 6, 5]);
        assert_eq!([frame.width, frame.height], [6, 5]);
    }
}

#[cfg(test)]
mod drawing_pipeline_tests {
    use super::*;
    use composition_core::{GeneratorOptions, MergeFormatSource, MergeOperation, ShapeMode, RampMode, RampData};

    #[test]
    fn swapped_merge_uses_logical_format_source_and_behind() {
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 6, height: 5 }, "A").unwrap();
        let b = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 1.0, 1.0], width: 3, height: 2 }, "B").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: MergeOperation::Behind, mix: 1.0, format_source: MergeFormatSource::B, swap: true }, "Merge").unwrap();
        graph.connect(a, merge, 0).unwrap(); graph.connect(b, merge, 1).unwrap();
        let (exec, prepared) = executor(&graph, &ProjectSettings::default(), merge, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [6, 5]);
        let result = exec.request_frame(merge, 0, 1, Region { x: 0, y: 0, width: 6, height: 5 }).unwrap();
        assert_eq!(result.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(result.raster(RASTER_CHANNEL).unwrap().pixels[29].rgba, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn shape_respects_crop_and_apply_can_extend_it() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 1.0, 1.0], width: 8, height: 6 }, "Input").unwrap();
        let crop = graph.add(NodeOp::Crop { x: 1, y: 1, width: 2, height: 2 }, "Crop").unwrap();
        let shape = graph.add(NodeOp::Shape { mode: ShapeMode::Box, rgba: [1.0, 0.0, 0.0, 1.0], corner_one: [4.0, 3.0], corner_two: [7.0, 5.0], options: GeneratorOptions::default() }, "Shape").unwrap();
        graph.connect(source, crop, 0).unwrap(); graph.connect(crop, shape, 0).unwrap();
        let (exec, prepared) = executor(&graph, &ProjectSettings::default(), shape, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [8, 6]);
        let region = Region { x: 0, y: 0, width: 8, height: 6 };
        let result = exec.request_frame(shape, 0, 1, region).unwrap();
        assert_eq!(result.raster_info().unwrap().crop_bounds, Some([1, 1, 3, 3]));
        let pixels = &result.raster(RASTER_CHANNEL).unwrap().pixels;
        assert_eq!(pixels[9].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(pixels[0].rgba, [0.0; 4]);
        graph.set_op(shape, NodeOp::Shape { mode: ShapeMode::Box, rgba: [1.0, 0.0, 0.0, 1.0], corner_one: [4.0, 3.0], corner_two: [7.0, 5.0], options: GeneratorOptions { use_crop: false, apply: true, ..GeneratorOptions::default() } }).unwrap();
        let (exec, _) = executor(&graph, &ProjectSettings::default(), shape, 1, ExecutionContext::Preview).unwrap();
        let result = exec.request_frame(shape, 0, 1, region).unwrap();
        assert_eq!(result.raster_info().unwrap().crop_bounds, Some([1, 1, 7, 5]));
        let pixels = &result.raster(RASTER_CHANNEL).unwrap().pixels;
        assert_eq!(pixels[9].rgba, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(pixels[28].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(pixels[0].rgba, [0.0; 4]);
    }

    #[test]
    fn ramp_without_input_uses_fallback_and_is_roi_independent() {
        let mut graph = Graph::new();
        let mut gradient = RampData::default(); gradient.start.point = [0.0, 0.0]; gradient.end.point = [8.0, 0.0];
        let ramp = graph.add(NodeOp::Ramp { mode: RampMode::Linear, gradient, options: GeneratorOptions { width: 8, height: 4, ..GeneratorOptions::default() } }, "Ramp").unwrap();
        let (exec, prepared) = executor(&graph, &ProjectSettings::default(), ramp, 1, ExecutionContext::Preview).unwrap();
        assert_eq!([prepared.render.width, prepared.render.height], [8, 4]);
        let full = exec.request_frame(ramp, 0, 1, Region { x: 0, y: 0, width: 8, height: 4 }).unwrap();
        let tile = exec.request_frame(ramp, 0, 1, Region { x: 4, y: 2, width: 4, height: 1 }).unwrap();
        assert_eq!(&full.raster(RASTER_CHANNEL).unwrap().pixels[20..24], &tile.raster(RASTER_CHANNEL).unwrap().pixels[..]);
    }
}

#[cfg(test)]
mod data_fallback_revision_tests {
    use super::*;

    #[test]
    fn particle_only_input_uses_configured_fallback_even_with_apply_enabled() {
        let mut graph = Graph::new();
        let emit = graph.add(NodeOp::particle_emit_default(), "Emit").unwrap();
        let mut op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { fallback_width, fallback_height, apply_to_input, .. } = &mut op {
            *fallback_width = 17; *fallback_height = 9; *apply_to_input = true;
        }
        let render = graph.add(op, "Particle Render").unwrap();
        graph.connect(emit, render, 0).unwrap();
        let settings = ProjectSettings { width: 320, height: 240, ..Default::default() };
        assert_eq!(raster_dimensions(&graph, &settings, render, 1).unwrap(), [17, 9]);
    }
}
