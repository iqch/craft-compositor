#![forbid(unsafe_code)]

use composition_core::{merge_pixel, MergeFormatSource, MergeOperation, Node, NodeOp, Pixel, RasterFormat, RasterInfo};
use composition_node_api::{raster_output, Channel, ChannelContract, NodeKernel, OutputDescription, Packet, Raster, Region, RenderRequest, UpstreamRequests, DIRTY_CHANNEL, RASTER_CHANNEL, RASTER_INFO_CHANNEL};

pub struct MergeKernel;

fn input_format(upstream: &dyn UpstreamRequests, slot: usize) -> Result<RasterFormat, String> {
    let description = upstream.input_output_description(slot)?.ok_or_else(|| format!("Merge input {} is disconnected", slot + 1))?;
    description.channels.into_iter().find_map(|channel| match channel.contract {
        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format),
        _ => None,
    }).ok_or_else(|| format!("Merge input {} has no raster format", slot + 1))
}

fn requested_part(request: RenderRequest, dimensions: [u32; 2]) -> Option<Region> {
    let x0 = request.region.x;
    let y0 = request.region.y;
    let x1 = x0.saturating_add(request.region.width).min(dimensions[0]);
    let y1 = y0.saturating_add(request.region.height).min(dimensions[1]);
    if x0 >= x1 || y0 >= y1 { None } else { Some(Region { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }) }
}

fn sample(raster: Option<&Raster>, x: u32, y: u32, crop: Option<[u32; 4]>) -> Pixel {
    if crop.is_some_and(|[left, top, right, bottom]| x < left || y < top || x >= right || y >= bottom) { return Pixel { rgba: [0.0; 4] }; }
    let Some(raster) = raster else { return Pixel { rgba: [0.0; 4] }; };
    if x < raster.region.x || y < raster.region.y || x >= raster.region.x + raster.region.width || y >= raster.region.y + raster.region.height {
        return Pixel { rgba: [0.0; 4] };
    }
    raster.pixels[(y - raster.region.y) as usize * raster.region.width as usize + (x - raster.region.x) as usize]
}


fn merged_crop(bounds: [Option<[u32; 4]>; 2], sizes: [[u32; 2]; 2], output_size: [u32; 2], mix: f32) -> Option<[u32; 4]> {
    let mut combined: Option<[u32; 4]> = None;
    for slot in 0..2 {
        if slot == 0 && mix == 0.0 { continue; }
        let [left, top, right, bottom] = bounds[slot].unwrap_or([0, 0, sizes[slot][0], sizes[slot][1]]);
        let right = right.min(output_size[0]);
        let bottom = bottom.min(output_size[1]);
        if left >= right || top >= bottom { continue; }
        combined = Some(if let Some([x0, y0, x1, y1]) = combined { [x0.min(left), y0.min(top), x1.max(right), y1.max(bottom)] } else { [left, top, right, bottom] });
    }
    combined
}

impl NodeKernel for MergeKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        let (operation, mix, format_source, swap) = match &node.op {
            NodeOp::Merge { operation, mix, format_source, swap } => (*operation, *mix, *format_source, *swap),
            NodeOp::Over => (MergeOperation::Over, 1.0, MergeFormatSource::B, false),
            _ => return Err(format!("node {} is not a Merge node", node.id)),
        };
        if output != 0 { return Err(format!("Merge node {} has no output {output}", node.id)); }
        let slots = if swap { [1, 0] } else { [0, 1] };
        let formats = [input_format(upstream, slots[0])?, input_format(upstream, slots[1])?];
        let sizes = [formats[0].dimensions.ok_or("Merge A input has no raster dimensions")?, formats[1].dimensions.ok_or("Merge B input has no raster dimensions")?];
        let output_size = sizes[format_source.input_index()];
        request.region.validate((output_size[0], output_size[1]))?;
        let mut inputs = [None, None];
        for slot in 0..2 {
            if let Some(region) = requested_part(request, sizes[slot]) {
                let input_request = RenderRequest { region, frame: request.frame, canvas: (sizes[slot][0], sizes[slot][1]) };
                inputs[slot] = Some(upstream.input(slots[slot], input_request)?);
                let raster = inputs[slot].as_ref().unwrap().raster(RASTER_CHANNEL).or_else(|_| inputs[slot].as_ref().unwrap().raster("RGBA"))?;
                let contains = raster.region.x <= region.x && raster.region.y <= region.y && raster.region.x.saturating_add(raster.region.width) >= region.x.saturating_add(region.width) && raster.region.y.saturating_add(raster.region.height) >= region.y.saturating_add(region.height);
                if !contains { return Err(format!("Merge input {} does not cover requested region", slot + 1)); }
            }
        }
        let rasters = [inputs[0].as_ref().map(|packet| packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))).transpose()?, inputs[1].as_ref().map(|packet| packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))).transpose()?];
        let mut metadata = [None, None];
        for slot in 0..2 {
            metadata[slot] = if let Some(packet) = inputs[slot].as_ref() {
                packet.raster_info().cloned()
            } else {
                let sample = upstream.input(slots[slot], RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame: request.frame, canvas: (sizes[slot][0], sizes[slot][1]) })?;
                sample.raster_info().cloned()
            };
        }
        let crops = [metadata[0].as_ref().and_then(|info| info.crop_bounds), metadata[1].as_ref().and_then(|info| info.crop_bounds)];
        let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Merge ROI exceeds address space")?;
        let mut pixels = Vec::with_capacity(count);
        for y in request.region.y..request.region.y + request.region.height {
            for x in request.region.x..request.region.x + request.region.width {
                pixels.push(merge_pixel(sample(rasters[0], x, y, crops[0]), sample(rasters[1], x, y, crops[1]), operation, mix));
            }
        }
        let mut result = Packet::new();
        if let Some(source) = inputs[format_source.input_index()].as_ref() {
            for (name, channel) in source.channels() {
                if name != RASTER_CHANNEL && name != "RGBA" && name != RASTER_INFO_CHANNEL && name != DIRTY_CHANNEL {
                    result.insert(name.clone(), channel.clone())?;
                }
            }
        }
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        let mut info = RasterInfo::new(formats[format_source.input_index()].clone(), output_size)?;
        info.ndc_bounds = metadata[format_source.input_index()].as_ref().and_then(|info| info.ndc_bounds);
        info.crop_bounds = merged_crop(crops, sizes, output_size, mix);
        result.set_raster_info(info)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CroppedInputs;

    impl UpstreamRequests for CroppedInputs {
        fn input(&self, slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            let mut packet = Packet::new();
            let color = if slot == 0 { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
            let count = request.region.width as usize * request.region.height as usize;
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight(color); count])?))?;
            let mut info = RasterInfo::new(RasterFormat::rgba32f(Some([4, 2])), [4, 2])?;
            info.crop_bounds = Some(if slot == 0 { [0, 0, 2, 2] } else { [2, 0, 4, 2] });
            packet.set_raster_info(info)?;
            Ok(std::sync::Arc::new(packet))
        }

        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }

        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> {
            Ok(Some(raster_output("raster", RasterFormat::rgba32f(Some([4, 2])))))
        }
    }

    #[test]
    fn merge_kernel_uses_crops_of_both_inputs() {
        let mut graph = composition_core::Graph::new();
        let source_a = graph.add(NodeOp::ImageInput, "A").unwrap();
        let source_b = graph.add(NodeOp::ImageInput, "B").unwrap();
        let merge = graph.add(NodeOp::merge_default(), "Merge").unwrap();
        graph.connect(source_a, merge, 0).unwrap();
        graph.connect(source_b, merge, 1).unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 4, height: 2 }, frame: 1, canvas: (4, 2) };
        let result = MergeKernel.evaluate(graph.node(merge).unwrap(), 0, request, &CroppedInputs).unwrap();
        assert_eq!(result.raster_info().unwrap().crop_bounds, Some([0, 0, 4, 2]));
        let pixels = &result.raster(RASTER_CHANNEL).unwrap().pixels;
        assert_eq!(pixels[0].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(pixels[3].rgba, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn merge_masks_pixels_outside_each_input_crop() {
        let raster = Raster::new(Region { x: 0, y: 0, width: 3, height: 1 }, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 3]).unwrap();
        assert_eq!(sample(Some(&raster), 0, 0, Some([1, 0, 3, 1])).rgba, [0.0; 4]);
        assert_eq!(sample(Some(&raster), 1, 0, Some([1, 0, 3, 1])).rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(sample(Some(&raster), 2, 0, None).rgba, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn merge_metadata_combines_two_crops_and_respects_mix() {
        let bounds = [Some([1, 1, 3, 3]), Some([4, 0, 6, 2])];
        assert_eq!(merged_crop(bounds, [[8, 5], [8, 5]], [8, 5], 1.0), Some([1, 0, 6, 3]));
        assert_eq!(merged_crop(bounds, [[8, 5], [8, 5]], [8, 5], 0.0), Some([4, 0, 6, 2]));
        assert_eq!(merged_crop([Some([5, 0, 8, 2]), None], [[8, 5], [3, 2]], [4, 4], 1.0), Some([0, 0, 3, 2]));
        assert_eq!(merged_crop([Some([5, 0, 8, 2]), Some([6, 0, 8, 2])], [[8, 5], [8, 5]], [4, 4], 1.0), None);
    }
}
