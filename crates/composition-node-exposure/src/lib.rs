#![forbid(unsafe_code)]

use composition_core::{Node, NodeOp, Pixel};
use composition_node_api::{raster_output, Channel, NodeKernel, OutputDescription, Packet, Raster, RasterFormat, RenderRequest, UpstreamRequests, DIRTY_CHANNEL, RASTER_CHANNEL};

pub struct ExposureKernel;

impl NodeKernel for ExposureKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        let NodeOp::Exposure { stops } = &node.op else {
            return Err(format!("node {} is not an Exposure node", node.id));
        };
        if output != 0 {
            return Err(format!("Exposure node {} has no implementation for output {output}", node.id));
        }
        let incoming = upstream.input(0, request)?;
        let raster = incoming.raster(RASTER_CHANNEL).or_else(|_| incoming.raster("RGBA"))?;
        if raster.region != request.region {
            return Err(format!("Exposure node {} expects the requested ROI {:?}, got {:?}", node.id, request.region, raster.region));
        }
        let gain = 2.0_f32.powf(*stops);
        let pixels = raster.pixels.iter().map(|pixel| {
            let [r, g, b, a] = pixel.rgba;
            Pixel { rgba: [r * gain, g * gain, b * gain, a] }
        }).collect();
        let mut result = Packet::new();
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        let spatial_raster = if incoming.channel(RASTER_CHANNEL).is_some() { RASTER_CHANNEL } else { "RGBA" };
        result.copy_transform_from(RASTER_CHANNEL, &incoming, spatial_raster)?;
        for (name, channel) in incoming.channels() {
            if name != RASTER_CHANNEL && name != "RGBA" && name != DIRTY_CHANNEL {
                result.copy_channel_from(name, &incoming, name)?;
            }
        }
        Ok(result)
    }
}
