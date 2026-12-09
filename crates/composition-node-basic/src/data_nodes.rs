use composition_core::{Node, NodeOp};
use composition_node_api::{Channel, Packet, RenderRequest, UpstreamRequests};

fn channel_type(channel: &Channel) -> &'static str {
    match channel {
        Channel::Raster(_) => "raster", Channel::RasterInfo(_) => "raster_info", Channel::Curve(_) => "curve",
        Channel::Curves(_) => "curves", Channel::NativeCurves(_) => "native_curves", Channel::Spline(_) => "spline",
        Channel::Ramp(_) => "ramp", Channel::Static(_) => "static", Channel::Int2(_) => "int2",
        Channel::Point(_) | Channel::PointRgba { .. } => "point", Channel::Matrix(_) => "matrix",
        Channel::Particles(_) => "particles", Channel::Animated(_) => "animated", Channel::Binary(_) => "binary",
        Channel::Dirty(_) => "dirty",
    }
}

pub fn evaluate(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    match &node.op {
        NodeOp::DataFilter { excluded } => {
            let input = if node.inputs[0].is_some() { upstream.input(0, request)? } else { return Ok(Packet::new()); };
            let mut output = Packet::new();
            for (name, channel) in input.channels() {
                if !excluded.iter().any(|blocked| blocked == name) {
                    output.insert(name.clone(), channel.clone())?;
                    if let Some(origin) = input.channel_origin(name) { output.set_channel_origin(name, origin.clone())?; }
                }
            }
            Ok(output)
        }
        NodeOp::DataMerge { .. } => {
            let mut output = Packet::new();
            for (index, connected) in node.inputs.iter().enumerate() {
                if connected.is_none() { continue; }
                let input = upstream.input(index, request)?;
                for (name, channel) in input.channels() {
                    let target = if output.channel(name).is_some_and(|previous| channel_type(previous) != channel_type(channel)) {
                        format!("{name}::{}", channel_type(channel))
                    } else { name.clone() };
                    output.upsert(&target, channel.clone())?;
                    if let Some(origin) = input.channel_origin(name) {
                        output.set_channel_origin(&target, origin.clone())?;
                    } else {
                        output.clear_channel_origin(&target);
                    }
                }
            }
            Ok(output)
        }
        NodeOp::Point { points } => {
            let mut output = if node.inputs[0].is_some() { (*upstream.input(0, request)?).clone() } else { Packet::new() };
            for point in points {
                output.upsert(point.name.clone(), Channel::PointRgba { position: point.position, rgba: point.rgba })?;
            }
            Ok(output)
        }
        _ => Err("not a data operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{Graph, NamedPoint};
    use composition_node_api::{Region, Raster, RASTER_CHANNEL};
    use std::sync::Arc;

    struct Inputs(Vec<Packet>);
    impl UpstreamRequests for Inputs {
        fn input(&self, slot: usize, _: RenderRequest) -> Result<Arc<Packet>, String> {
            self.0.get(slot).cloned().map(Arc::new).ok_or("missing input".into())
        }
        fn external(&self, _: composition_core::NodeId, _: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _: usize) -> Result<Option<composition_node_api::OutputDescription>, String> { Ok(None) }
    }
    fn req() -> RenderRequest { RenderRequest { frame: 1, canvas: (2, 2), region: Region { x: 0, y: 0, width: 2, height: 2 } } }
    #[test]
    fn point_updates_named_channel_and_preserves_raster() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Point { points: vec![NamedPoint { name: "hand".into(), position: [4.0, 8.0], rgba: [0.2, 0.4, 0.6, 0.5] }] }, "Point").unwrap();
        let mut packet = Packet::new();
        packet.insert("hand", Channel::Point([0.0, 0.0])).unwrap();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(req().region, vec![composition_core::Pixel { rgba: [0.0; 4] }; 4]).unwrap())).unwrap();
        let source = graph.add(NodeOp::ImageInput, "Input").unwrap();
        graph.connect(source, id, 0).unwrap();
        let result = evaluate(graph.node(id).unwrap(), req(), &Inputs(vec![packet])).unwrap();
        assert_eq!(result.point("hand"), Some([4.0, 8.0]));
        assert!(matches!(result.channel("hand"), Some(Channel::PointRgba { rgba: [0.2, 0.4, 0.6, 0.5], .. })));
        assert!(result.raster(RASTER_CHANNEL).is_ok());
    }
    #[test]
    fn merge_overrides_matching_names_and_filter_removes_selected_channels() {
        let mut graph = Graph::new();
        let merge = graph.add(NodeOp::DataMerge { inputs: 2 }, "Merge").unwrap();
        let left = graph.add(NodeOp::ImageInput, "A").unwrap();
        let right = graph.add(NodeOp::ImageInput, "B").unwrap();
        graph.connect(left, merge, 0).unwrap();
        graph.connect(right, merge, 1).unwrap();
        let mut a = Packet::new(); a.insert("point", Channel::Point([1.0, 2.0])).unwrap(); a.insert("keep", Channel::Static(serde_json::json!(123))).unwrap();
        let mut b = Packet::new(); b.insert("point", Channel::Point([3.0, 4.0])).unwrap(); b.insert("keep", Channel::Point([8.0, 9.0])).unwrap();
        let result = evaluate(graph.node(merge).unwrap(), req(), &Inputs(vec![a, b])).unwrap();
        assert_eq!(result.point("point"), Some([3.0, 4.0]));
        assert_eq!(result.point("keep::point"), Some([8.0, 9.0]));
        let filter = graph.add(NodeOp::DataFilter { excluded: vec!["point".into()] }, "Filter").unwrap();
        graph.connect(merge, filter, 0).unwrap();
        let filtered = evaluate(graph.node(filter).unwrap(), req(), &Inputs(vec![result])).unwrap();
        assert!(filtered.channel("point").is_none());
        assert!(filtered.channel("keep").is_some());
    }
    #[test]
    fn merge_and_filter_preserve_creator_metadata_from_actual_source() {
        let mut graph = Graph::new();
        let merge = graph.add(NodeOp::DataMerge { inputs: 2 }, "Merge").unwrap();
        let left = graph.add(NodeOp::ImageInput, "A").unwrap();
        let right = graph.add(NodeOp::ImageInput, "B").unwrap();
        graph.connect(left, merge, 0).unwrap();
        graph.connect(right, merge, 1).unwrap();
        let mut a = Packet::new();
        a.insert("a", Channel::Point([1.0, 2.0])).unwrap();
        a.set_channel_origin("a", composition_node_api::ChannelOrigin { creator_node: left, frame: 3, composition_time_seconds: 0.125, created_unix_ns: 111 }).unwrap();
        let mut b = Packet::new();
        b.insert("a", Channel::Point([3.0, 4.0])).unwrap();
        b.set_channel_origin("a", composition_node_api::ChannelOrigin { creator_node: right, frame: 7, composition_time_seconds: 0.2916666666666667, created_unix_ns: 222 }).unwrap();
        let merged = evaluate(graph.node(merge).unwrap(), req(), &Inputs(vec![a, b])).unwrap();
        let origin = merged.channel_origin("a").unwrap().clone();
        assert_eq!((origin.creator_node, origin.frame, origin.created_unix_ns), (right, 7, 222));
        let filter = graph.add(NodeOp::DataFilter { excluded: vec![] }, "Filter").unwrap();
        graph.connect(merge, filter, 0).unwrap();
        let filtered = evaluate(graph.node(filter).unwrap(), req(), &Inputs(vec![merged])).unwrap();
        assert_eq!(filtered.channel_origin("a"), Some(&origin));
    }

}
