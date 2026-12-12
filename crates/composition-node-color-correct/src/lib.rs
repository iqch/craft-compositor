#![forbid(unsafe_code)]

use composition_core::{mask_value, Node, NodeOp, color_correct_pixel_masked};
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
        // A disconnected mask is full strength; connected masks are evaluated
        // at the exact same request ROI, so scanlines and full-frame agree.
        let mask = if node.inputs.get(1).copied().flatten().is_some() {
            let mask_packet = upstream.input(1, request)?;
            let mask = mask_packet.raster(RASTER_CHANNEL).or_else(|_| mask_packet.raster("RGBA"))?;
            if mask.region != request.region || mask.pixels.len() != raster.pixels.len() {
                return Err(format!("ColorCorrect node {} requires a mask raster matching the source ROI", node.id));
            }
            Some(mask_packet)
        } else { None };
        let mask_raster = mask.as_ref().map(|packet| packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))).transpose()?;
        let (channel, invert) = match &node.op { NodeOp::ColorCorrect { mask_channel, mask_invert, .. } => (*mask_channel, *mask_invert), _ => unreachable!() };
        let pixels = raster.pixels.iter().enumerate().map(|(index, pixel)| {
            let weight = mask_raster.as_ref().map_or(1.0, |mask| mask_value(mask.pixels[index], channel, invert));
            color_correct_pixel_masked(*pixel, &node.op, weight)
        }).collect();
        let mut result = Packet::new();
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        let raster_name = if incoming.channel(RASTER_CHANNEL).is_some() { RASTER_CHANNEL } else { "RGBA" };
        result.copy_transform_from(RASTER_CHANNEL, &incoming, raster_name)?;
        for channel_name in incoming.channels().keys() {
            if channel_name != RASTER_CHANNEL && channel_name != "RGBA" && channel_name != DIRTY_CHANNEL {
                result.copy_channel_from(channel_name, &incoming, channel_name)?;
            }
        }
        Ok(result)
    }
}


#[cfg(test)]
mod mask_roi_tests {
    use super::*;
    use std::sync::Arc;
    use composition_core::{Graph, MaskChannel, Pixel};
    use composition_node_api::{Region, OutputDescription};

    struct TwoInputs {
        source: Arc<Packet>,
        mask: Arc<Packet>,
    }
    impl UpstreamRequests for TwoInputs {
        fn input(&self, slot: usize, _request: RenderRequest) -> Result<Arc<Packet>, String> {
            match slot {
                0 => Ok(Arc::clone(&self.source)),
                1 => Ok(Arc::clone(&self.mask)),
                _ => Err("invalid input".into()),
            }
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }

    #[test]
    fn masked_correction_uses_second_input_at_exact_roi() {
        let mut op = NodeOp::color_correct_default();
        if let NodeOp::ColorCorrect { mask_channel, mask_invert, gain, .. } = &mut op {
            *mask_channel = MaskChannel::Alpha;
            *mask_invert = false;
            *gain = 1.8;
        }
        let mut graph = Graph::new();
        let id = graph.add(op, "Corrected").unwrap();
        let mut node = graph.node(id).unwrap().clone();
        node.inputs[0] = Some(101);
        node.inputs[1] = Some(102);
        let region = Region { x: 3, y: 5, width: 2, height: 1 };
        let request = RenderRequest { region, canvas: (16, 16), frame: 12 };
        let original = Pixel::from_straight([0.25, 0.35, 0.45, 0.6]);
        let mut source = Packet::new();
        source.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(region, vec![original; 2]).unwrap())).unwrap();
        let mut mask = Packet::new();
        let dark = Pixel::from_straight([1.0, 1.0, 1.0, 0.0]);
        let bright = Pixel::from_straight([1.0, 1.0, 1.0, 1.0]);
        mask.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(region, vec![dark, bright]).unwrap())).unwrap();
        let upstream = TwoInputs { source: Arc::new(source), mask: Arc::new(mask) };
        let result = ColorCorrectKernel.evaluate(&node, 0, request, &upstream).unwrap();
        let pixels = &result.raster(RASTER_CHANNEL).unwrap().pixels;
        assert_eq!(pixels[0].rgba, original.rgba, "black mask must leave source unchanged");
        assert!(pixels[1].rgba.iter().take(3).zip(original.rgba.iter()).any(|(new, old)| (*new - *old).abs() > 0.01), "white mask must apply correction");
        assert_eq!(pixels[1].rgba[3], original.rgba[3], "alpha preserved");
    }
}
