#![forbid(unsafe_code)]

use composition_core::{BoundaryMode, Node, NodeOp, Pixel};
use composition_node_api::{raster_output, Channel, NodeKernel, OutputDescription, Packet, Raster, RasterFormat, RenderRequest, UpstreamRequests, RASTER_CHANNEL};

pub struct ReadKernel;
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
