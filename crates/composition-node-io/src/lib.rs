#![forbid(unsafe_code)]

use composition_core::{BoundaryMode, Node, NodeOp, Pixel};
use composition_node_api::{raster_output, Channel, ChannelContract, ChannelDescription, NodeKernel, OutputDescription, Packet, Raster, RasterFormat, RenderRequest, UpstreamRequests, RASTER_CHANNEL, RASTER_INFO_CHANNEL, NATIVE_CURVES_CHANNEL};

pub struct ReadKernel;
/// Explicitly typed host boundary: combined, raster only, native curves only.
pub struct ExternalSourceKernel;
/// Passes on native CurveFile bundles without converting them into rasters.
pub struct CurveSelectKernel;

fn geometry_entries(context: &composition_core::ContextNode, key: &str) -> Vec<(String, serde_json::Value)> {
    match context.get(key) {
        Some(serde_json::Value::Object(entries)) => entries.into_iter().collect(),
        Some(serde_json::Value::Array(names)) => names.into_iter().filter_map(|name| name.as_str().map(|name| (name.to_owned(), serde_json::Value::Null))).collect(),
        _ => Vec::new(),
    }
}

fn spatial_context(packet: &mut Packet, context: &composition_core::ContextNode) -> Result<(), String> {
    for (name, value) in geometry_entries(context, "geometry:points") {
        if name.is_empty() || name.chars().any(char::is_control) { continue; }
        // Legacy host snapshots use [x, y]. A tint-bearing MovieClip uses
        // [x, y, r, g, b, a] with premultiplication *not* applied. The point
        // channel remains compatible with position-only consumers.
        let channel = value.as_array().and_then(|coords| {
            if coords.len() != 2 && coords.len() != 6 { return None; }
            let components = coords.iter().map(|value| value.as_f64().map(|value| value as f32)).collect::<Option<Vec<_>>>()?;
            if components.iter().any(|value| !value.is_finite()) { return None; }
            let position = [components[0], components[1]];
            if components.len() == 6 {
                let rgba = [components[2], components[3], components[4], components[5]];
                if rgba.iter().any(|value| !(0.0..=1.0).contains(value)) { return None; }
                Some(Channel::PointRgba { position, rgba })
            } else { Some(Channel::Point(position)) }
        }).unwrap_or(Channel::Point([0.0, 0.0]));
        let prefixed = format!("points.{name}");
        if packet.channel(&prefixed).is_none() { packet.insert(prefixed, channel.clone())?; }
        if packet.channel(&name).is_none() { packet.insert(name, channel)?; }
    }
    for (name, value) in geometry_entries(context, "geometry:frames") {
        if name.is_empty() || name.chars().any(char::is_control) { continue; }
        let matrix = value.as_array().filter(|rows| rows.len() == 3).and_then(|rows| {
            let mut result = [[0.0_f32; 3]; 3];
            for (row, items) in rows.iter().enumerate() {
                let items = items.as_array().filter(|items| items.len() == 3)?;
                for (col, item) in items.iter().enumerate() { result[row][col] = item.as_f64()? as f32; }
            }
            result.iter().flatten().all(|n| n.is_finite()).then_some(result)
        }).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let prefixed = format!("frames.{name}");
        if packet.channel(&prefixed).is_none() { packet.insert(prefixed, Channel::Matrix(matrix))?; }
        if packet.channel(&name).is_none() { packet.insert(name, Channel::Matrix(matrix))?; }
    }
    Ok(())
}

fn add_context_geometry(packet: &mut Packet, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<(), String> {
    if let Ok(context) = upstream.context_node(request) { spatial_context(packet, &context)?; }
    Ok(())
}

impl NodeKernel for ExternalSourceKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        let native = ChannelDescription { name: NATIVE_CURVES_CHANNEL.into(), contract: ChannelContract::NativeCurves };
        let mut combined = raster_output(&node.outputs[0].name, RasterFormat::rgba32f(None));
        combined.channels.push(native.clone());
        let raster = raster_output(&node.outputs[1].name, RasterFormat::rgba32f(None));
        let curves = OutputDescription { name: node.outputs[2].name.clone(), channels: vec![native] };
        vec![combined, raster, curves]
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        let NodeOp::ExternalSource { excluded } = &node.op else { return Err("ExternalSource kernel received another node kind".into()); };
        if output == 2 {
            let files = upstream.external_curves(node.id, request)?.ok_or_else(|| format!("ExternalSource {} has no native curves for frame {}", node.id, request.frame))?;
            let mut packet = Packet::new();
            packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(std::sync::Arc::new(composition_core::select_native_curves(&files, excluded))))?;
            add_context_geometry(&mut packet, request, upstream)?;
            return Ok(packet);
        }
        if output > 2 { return Err(format!("ExternalSource {} has no output {output}", node.id)); }
        let source = upstream.external(node.id, request)?.ok_or_else(|| format!("ExternalSource {} is not available for frame {}", node.id, request.frame))?;
        let raster = source.channel(RASTER_CHANNEL).or_else(|| source.channel("RGBA"));
        if output == 1 {
            let mut packet = Packet::new();
            let Some(Channel::Raster(image)) = raster else { return Err(format!("ExternalSource {} has no raster for frame {}", node.id, request.frame)); };
            packet.insert(RASTER_CHANNEL, Channel::Raster(image.clone()))?;
            if let Some(Channel::RasterInfo(info)) = source.channel(RASTER_INFO_CHANNEL) { packet.insert(RASTER_INFO_CHANNEL, Channel::RasterInfo(info.clone()))?; }
            packet.inherit_spatial(&source)?;
            add_context_geometry(&mut packet, request, upstream)?;
            return Ok(packet);
        }
        let mut packet = Packet::new();
        for (name, channel) in source.channels() {
            if name == "RGBA" { continue; }
            if name == NATIVE_CURVES_CHANNEL {
                if let Channel::NativeCurves(files) = channel {
                    packet.insert(name.clone(), Channel::NativeCurves(std::sync::Arc::new(composition_core::select_native_curves(files, excluded))))?;
                } else { return Err("ExternalSource native curves channel is not typed".into()); }
            } else { packet.insert(name.clone(), channel.clone())?; }
        }
        if packet.channel(RASTER_CHANNEL).is_none() {
            if let Some(Channel::Raster(image)) = raster { packet.insert(RASTER_CHANNEL, Channel::Raster(image.clone()))?; }
        }
        if packet.channel(NATIVE_CURVES_CHANNEL).is_none() {
            if let Some(curves) = upstream.external_curves(node.id, request)? {
                packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(std::sync::Arc::new(composition_core::select_native_curves(&curves, excluded))))?;
            }
        }
        if packet.channel(RASTER_CHANNEL).is_none() && packet.channel(NATIVE_CURVES_CHANNEL).is_none() {
            return Err(format!("ExternalSource {} provided neither raster nor curves", node.id));
        }
        add_context_geometry(&mut packet, request, upstream)?;
        Ok(packet)
    }
}

impl NodeKernel for CurveSelectKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        vec![OutputDescription {
            name: node.outputs[0].name.clone(),
            channels: vec![ChannelDescription { name: NATIVE_CURVES_CHANNEL.into(), contract: ChannelContract::NativeCurves }],
        }]
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        if output != 0 { return Err(format!("CurveSelect {} has no output {output}", node.id)); }
        let NodeOp::CurveSelect { excluded } = &node.op else { return Err("CurveSelect kernel received another node kind".into()); };
        let source = upstream.input(0, request)?;
        let Some(Channel::NativeCurves(files)) = source.channel(NATIVE_CURVES_CHANNEL) else { return Err("CurveSelect needs native.curves input".into()); };
        let mut packet = Packet::new();
        packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(std::sync::Arc::new(composition_core::select_native_curves(files, excluded))))?;
        if let Some(matrix) = source.channel_transform(NATIVE_CURVES_CHANNEL) { packet.set_channel_transform(NATIVE_CURVES_CHANNEL, matrix)?; }
        let mut output_index = 0;
        for (index, file) in files.iter().enumerate() {
            let name = composition_core::native_curve_name(file);
            if excluded.iter().any(|item| item == name) { continue; }
            let old_key = if name.is_empty() { format!("#{index}") } else { name.to_owned() };
            let new_key = if name.is_empty() { format!("#{output_index}") } else { name.to_owned() };
            if let Some(matrix) = source.object_transform(NATIVE_CURVES_CHANNEL, &old_key) { packet.set_object_transform(NATIVE_CURVES_CHANNEL, &new_key, matrix)?; }
            output_index += 1;
        }
        Ok(packet)
    }
}

pub struct WriteKernel;
pub struct ViewerKernel;

fn describe_outputs(node: &Node) -> Vec<OutputDescription> {
    node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
}

fn require_primary_output(node: &Node, output: usize) -> Result<(), String> {
    if output != 0 {
        return Err(format!("node {} has no implementation for output {output}", node.id));
    }
    Ok(())
}

fn map_source_frame(frame: i32, first: i32, last: i32, before: BoundaryMode, after: BoundaryMode) -> Result<Option<i32>, String> {
    if frame >= first && frame <= last {
        return Ok(Some(frame));
    }
    let mode = if frame < first { before } else { after };
    let first = i64::from(first);
    let last = i64::from(last);
    let frame = i64::from(frame);
    let len = last - first + 1;
    let mapped = match mode {
        BoundaryMode::Hold => return Ok(Some(if frame < first { first as i32 } else { last as i32 })),
        BoundaryMode::Black => return Ok(None),
        BoundaryMode::Error => return Err(format!("Read frame {frame} is outside source range {first}..={last}")),
        BoundaryMode::Loop => first + (frame - first).rem_euclid(len),
        BoundaryMode::Bounce if len == 1 => first,
        BoundaryMode::Bounce => {
            let span = len - 1;
            let phase = (frame - first).rem_euclid(span * 2);
            first + if phase <= span { phase } else { span * 2 - phase }
        }
    };
    i32::try_from(mapped).map(Some).map_err(|_| "Read source frame mapping overflow".into())
}

impl NodeKernel for ReadKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        describe_outputs(node)
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        require_primary_output(node, output)?;
        let mapped_frame = match &node.op {
            NodeOp::Read { first_frame, last_frame, before, after, .. } => map_source_frame(request.frame, *first_frame, *last_frame, *before, *after)?,
            NodeOp::ImageInput | NodeOp::ContainerInput { .. } => Some(request.frame),
            _ => return Err(format!("node {} is not a Read/ImageInput node", node.id)),
        };
        let Some(frame) = mapped_frame else {
            let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Read raster size overflow")?;
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight([0.0, 0.0, 0.0, 0.0]); count])?))?;
            return Ok(packet);
        };
        let source = upstream.external(node.id, RenderRequest { frame, ..request })?.ok_or_else(|| format!("Read source {} did not provide frame {frame} at ROI {:?}", node.id, request.region))?;
        if source.channel(RASTER_CHANNEL).is_some() {
            source.raster(RASTER_CHANNEL)?;
            return Ok((*source).clone());
        }
        let legacy = source.raster("RGBA")?;
        let mut converted = Packet::new();
        converted.insert(RASTER_CHANNEL, Channel::Raster(legacy.clone()))?;
        for (name, channel) in source.channels() {
            if name != "RGBA" {
                converted.insert(name.clone(), channel.clone())?;
            }
        }
        Ok(converted)
    }
}

impl NodeKernel for ViewerKernel {
    fn output_descriptions(&self, _node: &Node) -> Vec<OutputDescription> {
        Vec::new()
    }

    fn evaluate(&self, node: &Node, _output: usize, _request: RenderRequest, _upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        Err(format!("Viewer {} has no outputs; use the viewer display endpoint", node.id))
    }
}

impl NodeKernel for WriteKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        describe_outputs(node)
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        require_primary_output(node, output)?;
        if !matches!(&node.op, NodeOp::Write { .. } | NodeOp::Output | NodeOp::ContainerOutput { .. }) {
            return Err(format!("node {} is not a Write/Output node", node.id));
        }
        Ok((*upstream.input(0, request)?).clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn geometry_context_provides_named_point_and_matrix_channels_with_fallbacks() {
        use super::*;
        use composition_core::ContextNode;
        use serde_json::json;
        let context = ContextNode::from_json(8, 8.25, &json!({
            "geometry:points": {"Hand": [17.0, 21.0], "Missing": [0.0, 0.0]},
            "geometry:frames": {"Hand": [[0.0, -1.0, 17.0], [1.0, 0.0, 21.0], [0.0, 0.0, 1.0]]},
        })).unwrap();
        let mut packet = Packet::new();
        spatial_context(&mut packet, &context).unwrap();
        assert_eq!(packet.point("Hand"), Some([17.0, 21.0]));
        assert_eq!(packet.point("points.Hand"), Some([17.0, 21.0]));
        assert_eq!(packet.point("Missing"), Some([0.0, 0.0]));
        assert_eq!(packet.matrix("frames.Hand").unwrap()[0], [0.0, -1.0, 17.0]);
        let standalone = ContextNode::from_json(1, 1.0, &json!({"geometry:points": ["not_on_host"], "geometry:frames": ["not_on_host"]})).unwrap();
        let mut placeholders = Packet::new();
        spatial_context(&mut placeholders, &standalone).unwrap();
        assert_eq!(placeholders.point("not_on_host"), Some([0.0, 0.0]));
        assert_eq!(placeholders.matrix("frames.not_on_host"), Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]));
    }

    #[test]
    fn colored_context_point_reaches_typed_channels_without_changing_plain_points() {
        use super::*;
        use composition_core::ContextNode;
        use serde_json::json;
        let context = ContextNode::from_json(12, 12.0, &json!({
            "geometry:points": {"OBJ.emitter": [17.0, 21.0, 0.8, 0.2, 0.1, 0.35], "plain": [4.0, 9.0]}
        })).unwrap();
        let mut packet = Packet::new();
        spatial_context(&mut packet, &context).unwrap();
        assert!(matches!(packet.channel("OBJ.emitter"), Some(Channel::PointRgba { position, rgba }) if *position == [17.0, 21.0] && *rgba == [0.8, 0.2, 0.1, 0.35]));
        assert!(matches!(packet.channel("points.OBJ.emitter"), Some(Channel::PointRgba { .. })));
        assert_eq!(packet.point("OBJ.emitter"), Some([17.0, 21.0]));
        assert!(matches!(packet.channel("plain"), Some(Channel::Point(_))));
        assert_eq!(packet.point("plain"), Some([4.0, 9.0]));
        let malformed = ContextNode::from_json(12, 12.0, &json!({"geometry:points": {"bad": [4.0, 9.0, 1.2, 0.0, 0.0, 1.0]}})).unwrap();
        let mut fallback = Packet::new();
        spatial_context(&mut fallback, &malformed).unwrap();
        assert!(matches!(fallback.channel("bad"), Some(Channel::Point(_))));
        assert_eq!(fallback.point("bad"), Some([0.0, 0.0]));
    }

    #[test]
    fn external_source_outputs_keep_curves_and_raster_independent() {
        use super::*;
        use composition_core::{Graph, NodeOp};
        use composition_node_api::{Region, UpstreamRequests};
        use std::sync::Arc;

        struct Mixed;
        impl UpstreamRequests for Mixed {
            fn input(&self, _slot: usize, _request: RenderRequest) -> Result<Arc<Packet>, String> { Err("not connected".into()) }
            fn external(&self, _node: u64, request: RenderRequest) -> Result<Option<Arc<Packet>>, String> {
                let mut packet = Packet::new();
                packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight([0.7, 0.4, 0.2, 0.0])])?))?;
                packet.insert("focus", Channel::Point([0.5, 0.25]))?;
                packet.insert("pose", Channel::Matrix([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]))?;
                Ok(Some(Arc::new(packet)))
            }
            fn external_curves(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> { Ok(Some(Arc::new(vec![]))) }
            fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
        }
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ExternalSource { excluded: Vec::new() }, "Source").unwrap();
        let node = graph.node(source).unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame: 7, canvas: (1, 1) };
        let kernel = ExternalSourceKernel;
        let combined = kernel.evaluate(node, 0, request, &Mixed).unwrap();
        assert!(combined.raster(RASTER_CHANNEL).is_ok());
        assert!(matches!(combined.channel(NATIVE_CURVES_CHANNEL), Some(Channel::NativeCurves(_))));
        assert_eq!(combined.point("focus"), Some([0.5, 0.25]));
        let raster = kernel.evaluate(node, 1, request, &Mixed).unwrap();
        assert!(raster.raster(RASTER_CHANNEL).is_ok());
        assert!(raster.channel(NATIVE_CURVES_CHANNEL).is_none());
        assert_eq!(raster.point("focus"), Some([0.5, 0.25]));
        assert!(raster.matrix("pose").is_some());
        let curves = kernel.evaluate(node, 2, request, &Mixed).unwrap();
        assert!(curves.channel(RASTER_CHANNEL).is_none());
        assert!(matches!(curves.channel(NATIVE_CURVES_CHANNEL), Some(Channel::NativeCurves(_))));
    }

    use super::*;

    #[test]
    fn read_frame_boundaries() {
        use BoundaryMode::{Black, Bounce, Error, Hold, Loop};
        assert_eq!(map_source_frame(-1, 2, 4, Hold, Loop).unwrap(), Some(2));
        assert_eq!(map_source_frame(5, 2, 4, Hold, Loop).unwrap(), Some(2));
        assert_eq!(map_source_frame(6, 2, 4, Hold, Loop).unwrap(), Some(3));
        assert_eq!(map_source_frame(5, 2, 4, Hold, Bounce).unwrap(), Some(3));
        assert_eq!(map_source_frame(6, 2, 4, Hold, Bounce).unwrap(), Some(2));
        assert_eq!(map_source_frame(11, 3, 3, Bounce, Bounce).unwrap(), Some(3));
        assert_eq!(map_source_frame(0, 2, 4, Black, Hold).unwrap(), None);
        assert!(map_source_frame(10, 2, 4, Hold, Error).is_err());
        assert_eq!(map_source_frame(i32::MIN, i32::MIN + 1, i32::MAX, Loop, Loop).unwrap(), Some(i32::MAX));
    }
}
