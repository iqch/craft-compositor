#![forbid(unsafe_code)]

use composition_core::{Frame, Graph, JsonGraphAdapter, NodeId, NodeOp, Pixel, PreparedGraph, RenderSettings};
use composition_engine::PacketExecutor;
use composition_node_api::{Channel, ExternalSource, Packet, Raster, RasterFormat, Region, RenderRequest, RASTER_CHANNEL, NATIVE_CURVES_CHANNEL};
use craft_nurbs::CurveFile;
use composition_io_files::FileSource;
use serde_json::{Value, json};
use std::sync::Arc;

pub mod io_pipeline;

pub use composition_core::{ContextFields, ContextNode};

// Keep a string literal here: the local publishing script parses this declaration before Cargo runs.
pub const SOURCE_REVISION: &str = "CRAFT-COMPOSITOR-CORE-R84";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub first_frame: i32,
    pub last_frame: i32,
    pub frame_rate: f32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self { width: 640, height: 360, first_frame: 1, last_frame: 100, frame_rate: 24.0 }
    }
}

impl ProjectSettings {
    pub fn validate(&self) -> Result<(), String> {
        let pixels = (self.width as u64) * (self.height as u64);
        if pixels == 0 || pixels > 4_194_304 || self.last_frame < self.first_frame || self.last_frame as i64 - self.first_frame as i64 > 99_999 || !self.frame_rate.is_finite() || self.frame_rate <= 0.0 {
            return Err("invalid project dimensions, frame range or frame rate".into());
        }
        Ok(())
    }
}
pub const INPUT_NAME: &str = "AC_LAYER";
pub const OUTPUT_NAME: &str = "AC_RESULT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boundaries {
    pub reader: NodeId,
    pub writer: NodeId,
}

pub fn template(width: u32, height: u32) -> Result<Value, String> {
    let mut graph = Graph::new();
    let reader = graph.add(NodeOp::ExternalSource { excluded: Vec::new() }, INPUT_NAME).map_err(|error| error.to_string())?;
    let writer = graph.add(NodeOp::Write { filename: String::new(), first_frame: -99999, last_frame: 99999, frame_increment: 1, format: None, force_resolution: true, roi_rows: 16, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: false }, OUTPUT_NAME).map_err(|error| error.to_string())?;
    graph.connect(reader, writer, 0).map_err(|error| error.to_string())?;
    let viewer = graph.add(NodeOp::Viewer, "Viewer").map_err(|error| error.to_string())?;
    graph.connect(writer, viewer, 0).map_err(|error| error.to_string())?;
    let mut render = RenderSettings::for_output(writer, width, height);
    render.last_frame = 100;
    let script = PreparedGraph::new(graph, render)?;
    let mut data = serde_json::to_value(&script).map_err(|error| error.to_string())?;
    data["settings"] = json!({"width":width.min(1920).max(1),"height":height.min(1080).max(1),"first_frame":1,"last_frame":100,"frame_rate":24.0});
    let mut positions = serde_json::Map::new();
    positions.insert(reader.to_string(), json!([70.0,170.0]));
    positions.insert(writer.to_string(), json!([310.0,170.0]));
    positions.insert(viewer.to_string(), json!([550.0,170.0]));
    data["ui"] = json!({"positions":positions});
    Ok(data)
}

pub fn validate_script(data: &Value) -> Result<(PreparedGraph, Boundaries), String> {
    let script = JsonGraphAdapter.prepare_value(data.clone())?;
    let readers: Vec<_> = script.graph.nodes().iter().filter(|node| node.name == INPUT_NAME && matches!(&node.op, NodeOp::Read { .. } | NodeOp::ImageInput | NodeOp::ExternalSource { .. })).collect();
    let writers: Vec<_> = script.graph.nodes().iter().filter(|node| matches!(&node.op, NodeOp::Write { .. } | NodeOp::Output)).collect();
    if readers.len() != 1 || writers.len() != 1 { return Err("embedded effects require one AC_LAYER input and one AC_RESULT output".into()); }
    let (reader, writer) = (readers[0], writers[0]);
    if writer.name != OUTPUT_NAME { return Err("embedded effect output must be AC_RESULT".into()); }
    if script.graph.nodes().iter().any(|node| node.id != reader.id && (node.name == INPUT_NAME || matches!(&node.op, NodeOp::ImageInput | NodeOp::ExternalSource { .. }))) {
        return Err("only AC_LAYER may be an external image input; additional file Readers are supported".into());
    }
    if script.render.output != writer.id { return Err("embedded effect output must be AC_RESULT".into()); }
    if writer.inputs.first().and_then(|input| *input).is_none() { return Err("AC_RESULT must be connected to the graph".into()); }
    let boundaries = Boundaries { reader: reader.id, writer: writer.id };
    Ok((script, boundaries))
}

struct LayerSource {
    reader: Option<NodeId>,
    frame: Arc<Frame>,
    native_curves: Arc<Vec<CurveFile>>,
    files: FileSource,
}

impl ExternalSource for LayerSource {
    fn supports_parallel_roi(&self) -> bool { true }
    fn for_graph(&self, graph: Arc<Graph>) -> Option<Arc<dyn ExternalSource>> {
        Some(Arc::new(Self { reader: None, frame: Arc::clone(&self.frame), native_curves: Arc::clone(&self.native_curves), files: FileSource::new(graph) }))
    }

    fn read_curves(&self, node: NodeId, _frame: i32) -> Result<Option<Arc<Vec<CurveFile>>>, String> {
        if self.reader == Some(node) { return Ok(Some(Arc::clone(&self.native_curves))); }
        Ok(None)
    }

    fn describe_native_curves(&self, node: NodeId) -> Result<bool, String> {
        Ok(self.reader == Some(node) && !self.native_curves.is_empty())
    }

    fn describe_raster(&self, node: NodeId) -> Result<Option<RasterFormat>, String> {
        if self.reader == Some(node) {
            Ok(Some(RasterFormat::rgba32f(Some([self.frame.width, self.frame.height]))))
        } else {
            self.files.describe_raster(node)
        }
    }

    fn read(&self, node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String> {
        if self.reader != Some(node) { return self.files.read(node, request); }
        request.region.validate((self.frame.width, self.frame.height))?;
        let Region { x, y, width, height } = request.region;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for row in y..y + height {
            let offset = row as usize * self.frame.width as usize + x as usize;
            pixels.extend_from_slice(&self.frame.pixels[offset..offset + width as usize]);
        }
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        // The combined output always exposes both typed channels, even with no curves.
        packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(Arc::clone(&self.native_curves)))?;
        Ok(Some(packet))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderOutput {
    pub pixels: Vec<[f32; 4]>,
    pub crop_bounds: Option<[u32; 4]>,
}

pub fn render(script: &Value, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]]) -> Result<Vec<[f32; 4]>, String> {
    Ok(render_with_metadata(script, width, height, frame, premultiplied_rgba)?.pixels)
}

pub fn render_with_metadata(script: &Value, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]]) -> Result<RenderOutput, String> {
    let (prepared, boundary) = validate_script(script)?;
    let context = prepared.context_node_at(frame)?;
    render_prepared_layer(prepared, boundary, width, height, frame, context, premultiplied_rgba, &[])
}

pub fn render_with_metadata_and_context(script: &Value, width: u32, height: u32, render_frame: i32, context: &ContextNode, premultiplied_rgba: &[[f32; 4]]) -> Result<RenderOutput, String> {
    let (prepared, boundary) = validate_script(script)?;
    render_prepared_layer(prepared, boundary, width, height, render_frame, context.clone(), premultiplied_rgba, &[])
}

/// Preserve native geometry alongside the raster at the embedded AC_LAYER reader.
/// The files are validated before execution; no geometry is baked into pixels.
pub fn render_with_native_curves_and_context(script: &Value, width: u32, height: u32, render_frame: i32, context: &ContextNode, premultiplied_rgba: &[[f32; 4]], native_curves: &[CurveFile]) -> Result<RenderOutput, String> {
    let (prepared, boundary) = validate_script(script)?;
    render_prepared_layer(prepared, boundary, width, height, render_frame, context.clone(), premultiplied_rgba, native_curves)
}

fn render_prepared_layer(mut prepared: PreparedGraph, boundary: Boundaries, width: u32, height: u32, frame: i32, context: ContextNode, premultiplied_rgba: &[[f32; 4]], native_curves: &[CurveFile]) -> Result<RenderOutput, String> {
    prepared.graph.set_context_override(context);
    let result = render_branch_with_native_curves(&prepared.graph, boundary.writer, width, height, frame, premultiplied_rgba, native_curves)?;
    let count = (width as usize).checked_mul(height as usize).ok_or("image allocation overflow")?;
    let mut pixels = vec![[0.0; 4]; count];
    let copy_width = result.image.width.min(width) as usize;
    let copy_height = result.image.height.min(height) as usize;
    for y in 0..copy_height {
        let src = y * result.image.width as usize;
        let dst = y * width as usize;
        for x in 0..copy_width { pixels[dst + x] = result.image.pixels[src + x].rgba; }
    }
    let crop_bounds = result.crop_bounds.map(|[l,t,r,b]| [l.min(width), t.min(height), r.min(width), b.min(height)]);
    if crop_bounds.is_some_and(|[l,t,r,b]| l >= r || t >= b) { pixels.fill([0.0; 4]); return Ok(RenderOutput { pixels, crop_bounds: None }); }
    Ok(RenderOutput { pixels, crop_bounds })
}

#[derive(Debug, Clone)]
pub struct BranchOutput {
    pub image: Frame,
    pub crop_bounds: Option<[u32; 4]>,
}

pub fn render_branch(graph: &Graph, output: NodeId, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]]) -> Result<BranchOutput, String> {
    render_branch_with_native_curves(graph, output, width, height, frame, premultiplied_rgba, &[])
}

pub fn render_branch_with_native_curves(graph: &Graph, output: NodeId, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]], native_curves: &[CurveFile]) -> Result<BranchOutput, String> {
    render_branch_impl(graph,output,width,height,frame,premultiplied_rgba,native_curves,None)
}

/// Thumbnail computations must not pollute the actual composition's profiling results.
pub fn render_branch_thumbnail(graph:&Graph,output:NodeId,width:u32,height:u32,frame:i32,premultiplied_rgba:&[[f32;4]],native_curves:&[CurveFile])->Result<BranchOutput,String> {
    render_branch_impl(graph,output,width,height,frame,premultiplied_rgba,native_curves,Some(false))
}

fn render_branch_impl(graph:&Graph,output:NodeId,width:u32,height:u32,frame:i32,premultiplied_rgba:&[[f32;4]],native_curves:&[CurveFile],diagnostics:Option<bool>)->Result<BranchOutput,String> {
    let mut node = output;
    let mut port = 0;
    let mut consumers=Vec::new();
    loop {
        let instance = graph.node(node).ok_or("preview output is missing")?;
        if !matches!(instance.op, NodeOp::Viewer) && !(instance.name == OUTPUT_NAME && matches!(instance.op, NodeOp::Write { .. } | NodeOp::Output)) { break; }
        consumers.push(node);
        node = instance.inputs.first().copied().flatten().ok_or("preview output has no input")?;
        port = instance.input_outputs.first().copied().unwrap_or(0);
    }
    let mut executor = layer_executor_with_native_curves(graph, node, width, height, frame, premultiplied_rgba, native_curves)?;
    if let Some(enabled)=diagnostics {executor=executor.with_node_diagnostics(enabled);}
    let timer=executor.node_diagnostics_enabled().then(std::time::Instant::now);
    let [w,h] = executor.native_raster_size(node, port)?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 67_108_864 { return Err("branch raster exceeds pixel limit".into()); }
    let region = Region { x: 0, y: 0, width: w, height: h };
    let (pixels, crop_bounds) = executor.render_raster_frame(node, port, frame, region, true)?;
    if let Some(timer)=timer {
        let elapsed=timer.elapsed().as_nanos();
        for id in consumers {executor.record_consumer_execution(frame,id,elapsed);}
    }
    Ok(BranchOutput { image: Frame { width: w, height: h, pixels }, crop_bounds })
}

fn layer_executor(graph: &Graph, node: NodeId, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]]) -> Result<PacketExecutor, String> {
    layer_executor_with_native_curves(graph, node, width, height, frame, premultiplied_rgba, &[])
}

fn layer_executor_with_native_curves(graph: &Graph, node: NodeId, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]], native_curves: &[CurveFile]) -> Result<PacketExecutor, String> {
    if native_curves.len() > 1024 { return Err("too many native CurveFile sources".into()); }
    for file in native_curves { file.validate().map_err(|e| e.to_string())?; }
    let count = (width as usize).checked_mul(height as usize).ok_or("image allocation overflow")?;
    if count != premultiplied_rgba.len() || width == 0 || height == 0 || count > 67_108_864 { return Err("input surface dimensions do not match pixel buffer".into()); }
    if premultiplied_rgba.iter().flatten().any(|channel| !channel.is_finite()) { return Err("input surface has non-finite pixels".into()); }
    let reader = graph.nodes().iter().find(|node| node.name == INPUT_NAME && matches!(node.op, NodeOp::Read { .. } | NodeOp::ImageInput | NodeOp::ExternalSource { .. })).ok_or("AC_LAYER is missing")?.id;
    let mut settings = RenderSettings::for_output(node, width, height);
    settings.frame = frame;
    settings.first_frame = frame;
    settings.last_frame = frame;
    let context = match graph.context_override() {
        Some(context) => context.clone(),
        None => ContextNode::new(frame, f64::from(frame), graph.context_fields().clone())?,
    };
    let reader_graph = graph.resolved_reader_snapshot(frame, &context)?;
    let prepared = PreparedGraph::new(graph.clone(), settings)?.with_context_node(context);
    let source = LayerSource {
        reader: Some(reader),
        frame: Arc::new(Frame { width, height, pixels: premultiplied_rgba.iter().map(|rgba| Pixel { rgba: *rgba }).collect() }),
        files: FileSource::new(Arc::new(reader_graph)),
        native_curves: Arc::new(native_curves.to_vec()),
    };
    PacketExecutor::new(Arc::new(prepared), Arc::new(source))
}

pub fn request_layer_data(graph: &Graph, node: NodeId, port: usize, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]]) -> Result<Arc<Packet>, String> {
    layer_executor(graph, node, width, height, frame, premultiplied_rgba)?.request_data_frame(node, port, frame)
}

/// Request both raster and authored native geometry from one graph output.
pub fn request_layer_data_with_native_curves(graph: &Graph, node: NodeId, port: usize, width: u32, height: u32, frame: i32, premultiplied_rgba: &[[f32; 4]], native_curves: &[CurveFile]) -> Result<Arc<Packet>, String> {
    let executor = layer_executor_with_native_curves(graph, node, width, height, frame, premultiplied_rgba, native_curves)?;
    let descriptions = executor.output_descriptions(node)?;
    let description = descriptions.get(port).ok_or_else(|| format!("node {node} has no output {port}"))?;
    if !description.channels.iter().any(|channel| channel.name == RASTER_CHANNEL) {
        return executor.request_data_frame(node, port, frame);
    }
    let [raster_width, raster_height] = executor.native_raster_size(node, port)?;
    if raster_width == 0 || raster_height == 0 || u64::from(raster_width) * u64::from(raster_height) > 67_108_864 {
        return Err("layer raster exceeds pixel limit".into());
    }
    executor.request_native_frame(node, port, frame, Region { x: 0, y: 0, width: raster_width, height: raster_height })
}

pub fn crop_for_viewer(result: BranchOutput) -> Result<(Frame, [u32; 4]), String> {
    let image = result.image;
    let area = result.crop_bounds.unwrap_or([0, 0, image.width, image.height]);
    let [left, top, right, bottom] = area;
    if left >= right || top >= bottom || right > image.width || bottom > image.height { return Err("invalid viewer crop bounds".into()); }
    if area == [0,0,image.width,image.height] { return Ok((image, area)); }
    let mut pixels = Vec::with_capacity((right-left) as usize * (bottom-top) as usize);
    for y in top..bottom {
        let start = y as usize * image.width as usize + left as usize;
        pixels.extend_from_slice(&image.pixels[start..start + (right-left) as usize]);
    }
    Ok((Frame { width: right-left, height: bottom-top, pixels }, area))
}

pub fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub fn srgb_premul_to_linear(pixel: [f32; 4]) -> [f32; 4] {
    let a = pixel[3];
    if a <= 0.0 { return [0.0;4]; }
    [srgb_to_linear(pixel[0]/a)*a, srgb_to_linear(pixel[1]/a)*a, srgb_to_linear(pixel[2]/a)*a, a]
}

pub const FLOAT_RASTER_MAGIC: &[u8; 8] = b"CCF32V01";

pub fn encode_float_raster(width: u32, height: u32, frame: i32, pixels: &[[f32;4]]) -> Result<Vec<u8>, String> {
    let count = u64::from(width)*u64::from(height);
    if width == 0 || height == 0 || count > 67_108_864 || count as usize != pixels.len() { return Err("invalid float raster size".into()); }
    let mut bytes = Vec::with_capacity(20 + pixels.len()*16);
    bytes.extend_from_slice(FLOAT_RASTER_MAGIC);
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&frame.to_le_bytes());
    for pixel in pixels { for value in srgb_premul_to_linear(*pixel) { if !value.is_finite() { return Err("non-finite float raster".into()); } bytes.extend_from_slice(&value.to_le_bytes()); } }
    Ok(bytes)
}

pub fn decode_float_raster(bytes: &[u8]) -> Result<(u32,u32,i32,Vec<[f32;4]>), String> {
    if bytes.len() < 20 || &bytes[..8] != FLOAT_RASTER_MAGIC { return Err("invalid float raster header".into()); }
    let width = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| "invalid width")?);
    let height = u32::from_le_bytes(bytes[12..16].try_into().map_err(|_| "invalid height")?);
    let frame = i32::from_le_bytes(bytes[16..20].try_into().map_err(|_| "invalid frame")?);
    let count = u64::from(width)*u64::from(height);
    if width == 0 || height == 0 || count > 67_108_864 || bytes.len() as u64 != 20 + count*16 { return Err("invalid float raster payload".into()); }
    let mut pixels = Vec::with_capacity(count as usize);
    for chunk in bytes[20..].chunks_exact(16) {
        let mut pixel = [0.0;4];
        for (i, value) in pixel.iter_mut().enumerate() { *value = f32::from_le_bytes(chunk[i*4..i*4+4].try_into().map_err(|_| "invalid float")?); }
        if pixel.iter().any(|value| !value.is_finite()) { return Err("non-finite float raster".into()); }
        pixels.push(pixel);
    }
    Ok((width,height,frame,pixels))
}

#[cfg(test)]
mod tests {
    #[test]
    fn runtime_and_core_revision_match() {
        assert_eq!(super::SOURCE_REVISION, include_str!("../../../REVISION").trim_ascii());
    }

    use composition_core::BoundaryMode;

    #[test]
    fn embedded_reader_exposes_native_curves_and_pixels_in_the_same_packet() {
        use craft_nurbs::{CurveFile, color::{Color, Paint}, geom::Affine, model::{Appearance, Curve, StrokeStyle}};
        let mut graph = composition_core::Graph::new();
        let reader = graph.add(composition_core::NodeOp::ImageInput, super::INPUT_NAME).unwrap();
        let shape = composition_core::PolyData::default();
        let path = shape.native_path([1.0; 4]).unwrap();
        let curve = Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: StrokeStyle::new(Paint::solid(Color::WHITE), 2.0) }, colored: None, opacity: 1.0, visible: true };
        let file = CurveFile::new(curve);
        let packet = super::request_layer_data_with_native_curves(&graph, reader, 0, 2, 2, 1, &[[0.1, 0.2, 0.3, 1.0]; 4], &[file.clone()]).unwrap();
        let raster = packet.raster(composition_node_api::RASTER_CHANNEL).unwrap();
        assert_eq!(raster.region, composition_node_api::Region { x: 0, y: 0, width: 2, height: 2 });
        assert_eq!(raster.pixels.len(), 4);
        assert!(raster.pixels.iter().all(|pixel| pixel.rgba == [0.1, 0.2, 0.3, 1.0]));
        assert!(matches!(packet.channel(composition_node_api::NATIVE_CURVES_CHANNEL), Some(composition_node_api::Channel::NativeCurves(values)) if values.as_slice() == &[file]));
    }

    #[test]
    fn external_source_three_ports_preserve_raster_and_curves() {
        use craft_nurbs::{CurveFile, color::{Color, Paint}, geom::Affine, model::{Appearance, Curve, StrokeStyle}};
        use composition_node_api::{Channel, NATIVE_CURVES_CHANNEL, RASTER_CHANNEL};
        let mut graph = composition_core::Graph::new();
        let source = graph.add(composition_core::NodeOp::ExternalSource { excluded: Vec::new() }, super::INPUT_NAME).unwrap();
        let path = composition_core::PolyData::default().native_path([1.0; 4]).unwrap();
        let curve = Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: StrokeStyle::new(Paint::solid(Color::WHITE), 2.0) }, colored: None, opacity: 1.0, visible: true };
        let file = CurveFile::new(curve);
        let pixels = [[0.1, 0.2, 0.3, 1.0], [0.2, 0.1, 0.4, 0.7], [0.3, 0.4, 0.1, 0.5], [0.6, 0.5, 0.4, 1.0]];
        let combined = super::request_layer_data_with_native_curves(&graph, source, 0, 2, 2, 4, &pixels, std::slice::from_ref(&file)).unwrap();
        let returned_pixels = combined.raster(RASTER_CHANNEL).unwrap().pixels.iter().map(|pixel| pixel.rgba).collect::<Vec<_>>();
        assert_eq!(returned_pixels.as_slice(), pixels.as_slice());
        assert!(matches!(combined.channel(NATIVE_CURVES_CHANNEL), Some(Channel::NativeCurves(curves)) if curves.as_slice() == &[file.clone()]));
        let raster = super::request_layer_data_with_native_curves(&graph, source, 1, 2, 2, 4, &pixels, std::slice::from_ref(&file)).unwrap();
        assert_eq!(raster.raster(RASTER_CHANNEL).unwrap().pixels.len(), 4);
        assert!(raster.channel(NATIVE_CURVES_CHANNEL).is_none());
        let curves = super::request_layer_data_with_native_curves(&graph, source, 2, 2, 2, 4, &pixels, std::slice::from_ref(&file)).unwrap();
        assert!(curves.channel(RASTER_CHANNEL).is_none());
        assert!(matches!(curves.channel(NATIVE_CURVES_CHANNEL), Some(Channel::NativeCurves(curves)) if curves.as_slice() == &[file]));
    }

    #[test]
    fn embedded_context_api_preserves_legacy_pass_through_and_script() {
        let script = super::template(2, 2).unwrap();
        let original = script.clone();
        let pixels = vec![[0.2, 0.1, 0.3, 1.0]; 4];
        let context = super::ContextNode::from_json(5, 0.2375, &serde_json::json!({"strength": 0.8})).unwrap();
        let old = super::render_with_metadata(&script, 2, 2, 7, &pixels).unwrap();
        let new = super::render_with_metadata_and_context(&script, 2, 2, 7, &context, &pixels).unwrap();
        assert_eq!(old, new);
        assert_eq!(script, original);
    }

    use super::*;

    #[test]
    fn exposure_resolves_context_binding_in_embedded_render() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ImageInput, INPUT_NAME).unwrap();
        let exp = graph.add(NodeOp::Exposure { stops: 0.0 }, "Exposure").unwrap();
        let output = graph.add(NodeOp::Output, OUTPUT_NAME).unwrap();
        graph.connect(source, exp, 0).unwrap(); graph.connect(exp, output, 0).unwrap();
        graph.set_binding(exp, "stops", "$strength").unwrap();
        let script = serde_json::to_value(PreparedGraph::new(graph,RenderSettings::for_output(output,1,1)).unwrap()).unwrap();
        let context = ContextNode::from_json(1,0.0,&serde_json::json!({"strength":1.0})).unwrap();
        let result = render_with_metadata_and_context(&script,1,1,1,&context,&[[0.1,0.2,0.3,1.0]]).unwrap();
        assert!((result.pixels[0][0]-0.2).abs()<1.0e-5);
    }


    #[test]
    fn template_has_locked_single_source_and_sink() {
        let data = template(16, 12).unwrap();
        let (prepared, boundaries) = validate_script(&data).unwrap();
        assert!(matches!(prepared.graph.node(boundaries.reader).unwrap().op, NodeOp::ExternalSource { .. }));
        assert_eq!(prepared.graph.node(boundaries.reader).unwrap().outputs.len(), 3);
        assert_ne!(boundaries.reader, boundaries.writer);
        assert_eq!(prepared.graph.nodes().len(), 3);
        assert_eq!(prepared.render.output, boundaries.writer);
    }

    #[test]
    fn high_resolution_uses_editor_preview_bounds() {
        let script = template(4096, 4096).unwrap();
        assert_eq!(script["render"]["width"], 4096);
        assert_eq!(script["settings"]["width"], 1920);
        assert_eq!(script["settings"]["height"], 1080);
    }

    #[test]
    fn reader_writer_round_trip_float_pixels() {
        let script = template(2, 1).unwrap();
        let input = vec![[0.25, 0.5, 0.1, 0.5], [1.2, 0.0, 0.2, 1.0]];
        let output = render(&script, 2, 1, 9, &input).unwrap();
        assert_eq!(output, input);
    }

    #[test]
    fn embedded_memory_writer_accepts_smaller_upstream_canvas() {
        let mut script = template(4, 2).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let small = prepared.graph.add(NodeOp::Checkerboard {
            color_a: [0.9, 0.1, 0.2, 1.0], color_b: [0.9, 0.1, 0.2, 1.0],
            cell_size: 1.0, width: 2, height: 2,
        }, "SmallReaderLikeSource").unwrap();
        prepared.graph.connect(small, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let original = script.clone();
        let input = vec![[0.0; 4]; 8];
        let result = render_with_metadata(&script, 4, 2, 1, &input).unwrap();
        assert_eq!(result.pixels.len(), 8);
        for y in 0..2usize {
            for x in 0..4usize {
                let pixel = result.pixels[y * 4 + x];
                if x < 2 {
                    assert!(pixel[0] > 0.89 && pixel[1] > 0.09 && pixel[3] > 0.99);
                } else {
                    assert_eq!(pixel, [0.0; 4], "pixels outside the 2x2 source have no image content");
                }
            }
        }
        assert_eq!(script, original, "embedded output adapter must not modify the stored graph");
    }

    #[test]
    fn embedded_output_preserves_non_square_image_geometry() {
        let mut script = template(6, 3).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let small = prepared.graph.add(NodeOp::Checkerboard {
            color_a: [0.7, 0.3, 0.1, 1.0], color_b: [0.7, 0.3, 0.1, 1.0],
            cell_size: 1.0, width: 2, height: 2,
        }, "SquareReader").unwrap();
        prepared.graph.connect(small, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let result = render(&script, 6, 3, 1, &vec![[0.0; 4]; 18]).unwrap();
        for y in 0..3usize {
            for x in 0..6usize {
                let pixel = result[y * 6 + x];
                if x < 2 && y < 2 {
                    assert!((pixel[0] - 0.7).abs() < 1e-5);
                    assert!((pixel[1] - 0.3).abs() < 1e-5);
                    assert_eq!(pixel[3], 1.0);
                } else {
                    assert_eq!(pixel, [0.0; 4]);
                }
            }
        }
    }

    #[test]
    fn embedded_merge_uses_smaller_b_format_without_invalid_stage_roi() {
        let mut script = template(4, 2).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let small = prepared.graph.add(NodeOp::Checkerboard {
            color_a: [0.8, 0.2, 0.1, 1.0], color_b: [0.8, 0.2, 0.1, 1.0],
            cell_size: 1.0, width: 2, height: 2,
        }, "SmallFileSource").unwrap();
        let merge = prepared.graph.add(NodeOp::merge_default(), "Merge").unwrap();
        prepared.graph.connect(boundaries.reader, merge, 0).unwrap();
        prepared.graph.connect(small, merge, 1).unwrap();
        prepared.graph.connect(merge, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let result = render_with_metadata(&script, 4, 2, 1, &vec![[0.1, 0.2, 0.3, 1.0]; 8]).unwrap();
        assert_eq!(result.pixels.len(), 8, "Merge B is 2x2, output Stage is 4x2");
        assert!(result.pixels.iter().all(|pixel| pixel.iter().all(|channel| channel.is_finite())));
        assert!(result.pixels[0][3] > 0.99);
        assert_eq!(result.pixels[3], [0.0; 4], "the small Merge B canvas must not stretch across Stage");
    }

    #[test]
    fn embedded_memory_writer_preserves_crop_coordinates_without_resampling() {
        let mut script = template(4, 2).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let small = prepared.graph.add(NodeOp::Checkerboard {
            color_a: [0.9, 0.1, 0.2, 1.0], color_b: [0.9, 0.1, 0.2, 1.0],
            cell_size: 1.0, width: 2, height: 2,
        }, "SmallSource").unwrap();
        let crop = prepared.graph.add(NodeOp::Crop { x: 1, y: 0, width: 1, height: 1 }, "Crop").unwrap();
        prepared.graph.connect(small, crop, 0).unwrap();
        prepared.graph.connect(crop, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let result = render_with_metadata(&script, 4, 2, 1, &vec![[0.0; 4]; 8]).unwrap();
        assert_eq!(result.crop_bounds, Some([1, 0, 2, 1]));
    }

    #[test]
    fn crop_bounds_survive_into_embedded_result_without_changing_pixel_count() {
        let mut script = template(4, 3).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let crop = prepared.graph.add(NodeOp::Crop { x: 1, y: 1, width: 2, height: 1 }, "Crop").unwrap();
        prepared.graph.connect(boundaries.reader, crop, 0).unwrap();
        prepared.graph.connect(crop, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let input = vec![[0.2, 0.3, 0.4, 1.0]; 12];
        let result = render_with_metadata(&script, 4, 3, 1, &input).unwrap();
        assert_eq!(result.crop_bounds, Some([1, 1, 3, 2]));
        assert_eq!(result.pixels, input);
    }

    #[test]
    fn memory_output_evaluates_connected_effect_before_writer_preview() {
        let mut script = template(2, 1).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let invert = prepared.graph.add(NodeOp::Invert, "Invert").unwrap();
        prepared.graph.connect(boundaries.reader, invert, 0).unwrap();
        prepared.graph.connect(invert, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(&prepared.graph).unwrap();
        let input = [[0.25, 0.5, 0.75, 1.0], [0.1, 0.2, 0.3, 0.5]];
        let result = render(&script, 2, 1, 1, &input).unwrap();
        assert_eq!(result[0], [0.75, 0.5, 0.25, 1.0]);
        for (actual, expected) in result[1].iter().zip([0.4, 0.3, 0.2, 0.5]) {
            assert!((actual - expected).abs() < 0.000001);
        }
    }

    #[test]
    fn transparent_pixels_remain_transparent_outside_layer_content() {
        let mut script = template(3, 2).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let invert = prepared.graph.add(NodeOp::Invert, "Invert").unwrap();
        prepared.graph.connect(boundaries.reader, invert, 0).unwrap();
        prepared.graph.connect(invert, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(&prepared.graph).unwrap();
        let input = [
            [0.0, 0.0, 0.0, 0.0], [0.1, 0.2, 0.3, 0.5], [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        ];
        let result = render(&script, 3, 2, 1, &input).unwrap();
        for (actual, expected) in result[1].iter().zip([0.4, 0.3, 0.2, 0.5]) {
            assert!((actual - expected).abs() < 0.000001);
        }
        for (index, pixel) in result.iter().enumerate() {
            if index != 1 { assert_eq!(*pixel, [0.0; 4], "transparent pixel {index} became visible"); }
        }
    }

    #[test]
    fn memory_output_evaluates_all_stripes() {
        let mut script = template(2, 3).unwrap();
        script["render"]["stripe_rows"] = json!(1);
        let input = vec![[0.7, 0.2, 0.1, 1.0]; 6];
        let result = render(&script, 2, 3, 1, &input).unwrap();
        assert_eq!(result, input);
    }

    #[test]
    fn extra_file_reader_is_accepted_without_replacing_ac_layer() {
        let mut script = template(2, 1).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let file = prepared.graph.add(NodeOp::Read {
            filename: "C:/some/local/image.png".into(), first_frame: 1, last_frame: 1,
            before: BoundaryMode::Hold, after: BoundaryMode::Hold,
        }, "FileRead").unwrap();
        let over = prepared.graph.add(NodeOp::Over, "Over").unwrap();
        prepared.graph.connect(boundaries.reader, over, 0).unwrap();
        prepared.graph.connect(file, over, 1).unwrap();
        prepared.graph.connect(over, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let (_, validated) = validate_script(&script).unwrap();
        assert_eq!(validated, boundaries);
    }

    #[test]
    fn file_reader_uses_a_local_file_while_ac_layer_keeps_its_pixels() {
        let mut script = template(1, 1).unwrap();
        let (mut prepared, boundaries) = validate_script(&script).unwrap();
        let path = std::env::temp_dir().join(format!("composecraft-read-{}-{}.bmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut bmp = vec![0u8; 58];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&58u32.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&1u32.to_le_bytes());
        bmp[22..26].copy_from_slice(&1u32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        bmp[34..38].copy_from_slice(&4u32.to_le_bytes());
        bmp[56] = 255;
        std::fs::write(&path, bmp).unwrap();
        let file = prepared.graph.add(NodeOp::Read { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "FileRead").unwrap();
        let over = prepared.graph.add(NodeOp::Over, "Over").unwrap();
        prepared.graph.connect(boundaries.reader, over, 0).unwrap();
        prepared.graph.connect(file, over, 1).unwrap();
        prepared.graph.connect(over, boundaries.writer, 0).unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        let rendered = render(&script, 1, 1, 1, &[[0.0, 0.0, 0.0, 0.0]]);
        let _ = std::fs::remove_file(path);
        let pixel = rendered.unwrap()[0];
        assert!(pixel[0] > 0.98 && pixel[1] < 0.02 && pixel[2] < 0.02 && pixel[3] > 0.98);
    }

    #[test]
    fn remote_and_embedded_pan_merge_crop_share_native_pixels() {
        let mut script = template(8, 6).unwrap();
        let (mut prepared, boundary) = validate_script(&script).unwrap();
        let pan = prepared.graph.add(NodeOp::Pan { zoom_origin: [0.0,0.0], zoom: 1.0, zoom_neutral: 1.0, move_by: [1.25,0.5], targets: composition_core::TransformTargets::default() }, "Pan").unwrap();
        let background = prepared.graph.add(NodeOp::Background { rgba: [0.0,0.0,0.0,1.0], width: 5, height: 4 }, "Small B").unwrap();
        let merge = prepared.graph.add(NodeOp::merge_default(), "Merge").unwrap();
        let crop = prepared.graph.add(NodeOp::Crop { x: 1, y: 1, width: 3, height: 2 }, "Crop").unwrap();
        prepared.graph.connect(boundary.reader, pan, 0).unwrap();
        prepared.graph.connect(pan, merge, 0).unwrap();
        prepared.graph.connect(background, merge, 1).unwrap();
        prepared.graph.connect(merge, crop, 0).unwrap();
        prepared.graph.connect(crop, boundary.writer, 0).unwrap();
        let viewer = prepared.graph.nodes().iter().find(|node| matches!(node.op, NodeOp::Viewer)).unwrap().id;
        script["graph"] = serde_json::to_value(&prepared.graph).unwrap();
        let mut input = vec![[0.0;4];48];
        input[1] = [0.35,0.12,0.25,1.0];
        let native = render_branch(&prepared.graph, viewer, 8, 6, 7, &input).unwrap();
        assert_eq!([native.image.width,native.image.height], [5,4]);
        let (shown, area) = crop_for_viewer(native).unwrap();
        assert_eq!(area, [1,1,4,3]);
        assert_eq!([shown.width,shown.height],[3,2]);
        assert!(shown.pixels.iter().any(|pixel|pixel.rgba[0]>0.0));
        let embedded = render_with_metadata(&script,8,6,7,&input).unwrap();
        assert_eq!(embedded.crop_bounds, Some(area));
        for y in 0..shown.height { for x in 0..shown.width {
            assert_eq!(shown.pixel(x,y).unwrap().rgba, embedded.pixels[((y+area[1])*8+x+area[0]) as usize]);
        }}
    }

    #[test]
    fn float_raster_transfer_preserves_linear_input_and_frame() {
        let pixels = [[0.123456,0.242424,0.345678,0.65],[0.0;4]];
        let bytes = encode_float_raster(2,1,17,&pixels).unwrap();
        let (w,h,frame,decoded) = decode_float_raster(&bytes).unwrap();
        assert_eq!((w,h,frame),(2,1,17));
        assert_eq!(decoded, pixels.map(srgb_premul_to_linear));
        assert!(decode_float_raster(&bytes[..bytes.len()-1]).is_err());
    }

    #[test]
    fn rejects_an_unbound_external_source() {
        let mut script = template(2, 2).unwrap();
        let (mut prepared, _) = validate_script(&script).unwrap();
        prepared.graph.add(NodeOp::ImageInput, "OtherReader").unwrap();
        script["graph"] = serde_json::to_value(prepared.graph).unwrap();
        assert!(validate_script(&script).is_err());
    }
}
