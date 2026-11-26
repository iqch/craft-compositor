#![forbid(unsafe_code)]

use composition_core::{Node, NodeOp, color_correct_pixel};
use composition_node_api::{raster_output, Channel, NodeKernel, OutputDescription, Packet, Raster, RasterFormat, RenderRequest, UpstreamRequests, DIRTY_CHANNEL, RASTER_CHANNEL};

pub struct ColorCorrectKernel;

impl NodeKernel for ColorCorrectKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        if !matches!(node.op, NodeOp::ColorCorrect { .. }) || output != 0 {
            return Err(format!("ColorCorrect node {} has no implementation for output {output}", node.id));
        }
        let incoming = upstream.input(0, request)?;
        let raster = incoming.raster(RASTER_CHANNEL).or_else(|_| incoming.raster("RGBA"))?;
        if raster.region != request.region {
            return Err(format!("ColorCorrect node {} expects the requested ROI", node.id));
        }
        let pixels = raster.pixels.iter().map(|pixel| color_correct_pixel(*pixel, &node.op)).collect();
        let mut result = Packet::new();
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        for (channel_name, channel) in incoming.channels() {
            if channel_name != RASTER_CHANNEL && channel_name != "RGBA" && channel_name != DIRTY_CHANNEL {
                result.insert(channel_name.clone(), channel.clone())?;
            }
        }
        Ok(result)
    }
}
