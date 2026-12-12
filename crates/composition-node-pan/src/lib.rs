#![forbid(unsafe_code)]

use composition_core::{Node, NodeOp, TransformTargets, pan_matrix, matrix_from_basis};
use composition_node_api::{packet_size, Channel, NodeKernel, OutputDescription, Packet, RenderRequest, UpstreamRequests};

pub struct PanKernel;
pub struct TransformKernel;

pub fn unmap_point(point: [f32; 2], zoom_origin: [f32; 2], zoom: f32, move_by: [f32; 2]) -> [f32; 2] {
    let scale = 2.0_f32.powf(zoom);
    [zoom_origin[0] + (point[0]-move_by[0]-zoom_origin[0])/scale, zoom_origin[1] + (point[1]-move_by[1]-zoom_origin[1])/scale]
}

fn selected(targets: &TransformTargets, name: &str, channel: &Channel) -> bool {
    targets.named(name) && match channel {
        Channel::Raster(_) => targets.raster,
        Channel::Curve(_) | Channel::Curves(_) | Channel::NativeCurves(_) => targets.curves,
        Channel::Point(_) | Channel::PointRgba { .. } => targets.points,
        _ => false,
    }
}

fn metadata_output(node: &Node) -> Vec<OutputDescription> {
    node.outputs.iter().map(|port| OutputDescription { name: port.name.clone(), channels: Vec::new() }).collect()
}

fn apply_matrix(node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    if output != 0 || node.inputs.first().and_then(|value| *value).is_none() { return Err("spatial transform requires connected input 1 and output 0".into()); }
    let input = upstream.input(0, request)?;
    let (matrix, targets) = match &node.op {
        NodeOp::Pan { zoom_origin, zoom, zoom_neutral, move_by, targets } => (pan_matrix(*zoom_origin, *zoom - *zoom_neutral, *move_by), targets),
        NodeOp::Transform { basis, targets, .. } => {
            let dimensions = packet_size(&input).unwrap_or([request.canvas.0, request.canvas.1]);
            (matrix_from_basis(*basis, dimensions), targets)
        }
        _ => return Err("incorrect spatial node kernel".into()),
    };
    let mut result = (*input).clone();
    for (name, channel) in input.channels() {
        if !selected(targets, name, channel) { continue; }
        match channel {
            Channel::NativeCurves(files) => {
                for (index, file) in files.iter().enumerate() {
                    let object = composition_core::native_curve_name(file);
                    let key = if object.is_empty() { format!("#{index}") } else { object.to_owned() };
                    if targets.named(&key) { result.append_object_transform(name, &key, matrix)?; }
                }
            }
            Channel::Curves(curves) => {
                for (index, curve) in curves.iter().enumerate() {
                    let key = format!("{}:{}", index, curve.name);
                    if targets.named(&curve.name) && targets.named(&key) { result.append_object_transform(name, &key, matrix)?; }
                }
            }
            Channel::Curve(curve) if !targets.named(&curve.name) => {},
            _ => result.append_channel_transform(name, matrix)?,
        }
    }
    Ok(result)
}

impl NodeKernel for PanKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> { metadata_output(node) }
    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> { apply_matrix(node, output, request, upstream) }
}
impl NodeKernel for TransformKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> { metadata_output(node) }
    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> { apply_matrix(node, output, request, upstream) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{Graph, Pixel};
    use composition_node_api::{Raster, Region, RASTER_CHANNEL};
    use std::sync::Arc;
    struct Source(Packet);
    impl UpstreamRequests for Source {
        fn input(&self, _: usize, _: RenderRequest) -> Result<Arc<Packet>, String> { Ok(Arc::new(self.0.clone())) }
        fn external(&self, _: u64, _: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }
    fn request() -> RenderRequest { RenderRequest { region: Region {x:0,y:0,width:2,height:2}, frame:1, canvas:(2,2) } }
    fn packet() -> Packet {
        let mut packet=Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request().region, vec![Pixel::from_straight([1.0,0.0,0.0,1.0]);4]).unwrap())).unwrap();
        packet.insert("joint", Channel::Point([4.0,5.0])).unwrap();
        packet
    }
    #[test] fn pan_preserves_pixel_allocation_and_records_matrix() {
        let mut graph=Graph::new();let upstream=graph.add(NodeOp::ImageInput,"Source").unwrap();
        let pan=graph.add(NodeOp::Pan {zoom_origin:[0.0,0.0],zoom:1.0,zoom_neutral:0.0,move_by:[3.0,5.0],targets:TransformTargets::default()},"Pan").unwrap();
        graph.connect(upstream,pan,0).unwrap();
        let input=packet();let source_pixels=input.raster(RASTER_CHANNEL).unwrap().pixels.clone();
        let result=PanKernel.evaluate(graph.node(pan).unwrap(),0,request(),&Source(input)).unwrap();
        assert!(Arc::ptr_eq(&source_pixels,&result.raster(RASTER_CHANNEL).unwrap().pixels));
        assert_eq!(result.channel_transform(RASTER_CHANNEL).unwrap()[0], [2.0,0.0,3.0]);
        assert_eq!(result.point("joint"), Some([4.0,5.0]));
        assert_eq!(result.channel_transform("joint").unwrap()[1][2], 5.0);
    }
    #[test] fn transform_respects_selection() {
        let mut graph=Graph::new();let upstream=graph.add(NodeOp::ImageInput,"Source").unwrap();
        let mut targets=TransformTargets::default();targets.points=false;
        let node=graph.add(NodeOp::Transform {basis:[[0.0,0.0],[2.0,0.0],[0.0,1.0]],rotate_pivot:[0.5,0.5],scale_pivot:[0.5,0.5],targets},"Transform").unwrap();
        graph.connect(upstream,node,0).unwrap();
        let result=TransformKernel.evaluate(graph.node(node).unwrap(),0,request(),&Source(packet())).unwrap();
        assert_eq!(result.channel_transform(RASTER_CHANNEL).unwrap()[0][0],2.0);
        assert_eq!(result.channel_transform("joint").unwrap(),composition_node_api::IDENTITY_MATRIX);
    }
}
