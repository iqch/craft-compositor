#![forbid(unsafe_code)]

use composition_core::{merge_pixel, MergeFormatSource, MergeOperation, Node, NodeOp, Pixel, RasterFormat, RasterInfo};
use composition_node_api::{raster_output, Channel, ChannelContract, ChannelDescription, NodeKernel, OutputDescription, Packet, Raster, Region, RenderRequest, UpstreamRequests, CURVE_CHANNEL, CURVES_CHANNEL, NATIVE_CURVES_CHANNEL, DIRTY_CHANNEL, RASTER_CHANNEL, RASTER_INFO_CHANNEL};

pub struct MergeKernel;

fn input_format(upstream: &dyn UpstreamRequests, slot: usize) -> Result<Option<RasterFormat>, String> {
    let Some(description) = upstream.input_output_description(slot)? else { return Ok(None); };
    Ok(description.channels.into_iter().find_map(|channel| match channel.contract {
        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format),
        _ => None,
    }))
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
        node.outputs.iter().map(|port| {
            let mut description = raster_output(&port.name, RasterFormat::rgba32f(None));
            description.channels.extend([
                ChannelDescription { name: CURVE_CHANNEL.into(), contract: ChannelContract::Curve },
                ChannelDescription { name: CURVES_CHANNEL.into(), contract: ChannelContract::Curves },
                ChannelDescription { name: NATIVE_CURVES_CHANNEL.into(), contract: ChannelContract::NativeCurves },
            ]);
            description
        }).collect()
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
        let sizes = [formats[0].as_ref().map(|fmt| fmt.dimensions.unwrap_or([request.canvas.0, request.canvas.1])), formats[1].as_ref().map(|fmt| fmt.dimensions.unwrap_or([request.canvas.0, request.canvas.1]))];
        let preferred = format_source.input_index();
        let output_size = sizes[preferred].or(sizes[1-preferred]).unwrap_or([request.canvas.0, request.canvas.1]);
        request.region.validate((output_size[0], output_size[1]))?;
        let mut inputs = [None, None];
        for slot in 0..2 {
            if upstream.input_output_description(slots[slot])?.is_none() { continue; }
            let region = match sizes[slot] {
                Some(size) => requested_part(request, size),
                None => Some(Region { x: 0, y: 0, width: 1, height: 1 }),
            };
            if let Some(region) = region {
                let canvas = sizes[slot].map(|size| (size[0], size[1])).unwrap_or(request.canvas);
                let packet = upstream.input(slots[slot], RenderRequest { region, frame: request.frame, canvas })?;
                if sizes[slot].is_some() {
                    if let Some(Channel::Raster(raster)) = packet.channel(RASTER_CHANNEL).or_else(|| packet.channel("RGBA")) {
                        let contains = raster.region.x <= region.x && raster.region.y <= region.y && raster.region.x.saturating_add(raster.region.width) >= region.x.saturating_add(region.width) && raster.region.y.saturating_add(raster.region.height) >= region.y.saturating_add(region.height);
                        if !contains { return Err(format!("Merge input {} does not cover requested region", slot + 1)); }
                    }
                }
                inputs[slot] = Some(packet);
            }
        }
        let mut result = Packet::new();
        let mut curves = Vec::new();
        let mut native_curves = Vec::new();
        let order = if matches!(operation, MergeOperation::Behind) { [0,1] } else { [1,0] };
        for index in order {
            if index == 0 && mix <= 0.0 { continue; }
            let Some(source) = inputs[index].as_ref() else { continue; };
            if let Some(Channel::Curve(curve)) = source.channel(CURVE_CHANNEL) { curves.push((**curve).clone()); }
            if let Some(Channel::Curves(values)) = source.channel(CURVES_CHANNEL) { curves.extend(values.iter().cloned()); }
            if let Some(Channel::NativeCurves(values)) = source.channel(NATIVE_CURVES_CHANNEL) { native_curves.extend(values.iter().cloned()); }
        }
        if !curves.is_empty() { result.insert(CURVES_CHANNEL, Channel::Curves(std::sync::Arc::new(curves)))?; }
        if !native_curves.is_empty() { result.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(std::sync::Arc::new(native_curves)))?; }
        if let Some(source) = inputs[preferred].as_ref() {
            for (name, channel) in source.channels() {
                if !matches!(name.as_str(), RASTER_CHANNEL | "RGBA" | RASTER_INFO_CHANNEL | DIRTY_CHANNEL | CURVE_CHANNEL | CURVES_CHANNEL | NATIVE_CURVES_CHANNEL) {
                    result.insert(name.clone(), channel.clone())?;
                }
            }
        }
        if formats.iter().all(Option::is_none) {
            if result.channel(CURVES_CHANNEL).is_none() && result.channel(NATIVE_CURVES_CHANNEL).is_none() { return Err("Merge has neither raster nor curve inputs".into()); }
            return Ok(result);
        }
        let rasters = [inputs[0].as_ref().and_then(|packet| packet.channel(RASTER_CHANNEL).or_else(|| packet.channel("RGBA"))).and_then(|channel| if let Channel::Raster(raster) = channel { Some(raster) } else { None }), inputs[1].as_ref().and_then(|packet| packet.channel(RASTER_CHANNEL).or_else(|| packet.channel("RGBA"))).and_then(|channel| if let Channel::Raster(raster) = channel { Some(raster) } else { None })];
        let metadata = [inputs[0].as_ref().and_then(|packet| packet.raster_info()), inputs[1].as_ref().and_then(|packet| packet.raster_info())];
        let crops = [metadata[0].and_then(|info| info.crop_bounds), metadata[1].and_then(|info| info.crop_bounds)];
        let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Merge ROI exceeds address space")?;
        let mut pixels = Vec::with_capacity(count);
        for y in request.region.y..request.region.y + request.region.height {
            for x in request.region.x..request.region.x + request.region.width {
                pixels.push(merge_pixel(sample(rasters[0], x, y, crops[0]), sample(rasters[1], x, y, crops[1]), operation, mix));
            }
        }
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        let format = formats[preferred].clone().or_else(|| formats[1-preferred].clone()).ok_or("Merge has no raster format")?;
        let mut info = RasterInfo::new(format, output_size)?;
        info.ndc_bounds = metadata[preferred].and_then(|value| value.ndc_bounds).or_else(|| metadata[1-preferred].and_then(|value| value.ndc_bounds));
        let crop_sizes = [sizes[0].unwrap_or([0,0]), sizes[1].unwrap_or([0,0])];
        info.crop_bounds = merged_crop(crops, crop_sizes, output_size, mix);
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

    struct CurvesOnlyInputs;
    impl UpstreamRequests for CurvesOnlyInputs {
        fn input(&self, slot: usize, _request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            let mut packet = Packet::new();
            let curve = composition_core::PolyData { name: format!("source_{slot}"), ..Default::default() };
            packet.insert(CURVE_CHANNEL, Channel::Curve(std::sync::Arc::new(curve)))?;
            Ok(std::sync::Arc::new(packet))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> {
            Ok(Some(OutputDescription { name: "Curve".into(), channels: vec![ChannelDescription { name: CURVE_CHANNEL.into(), contract: ChannelContract::Curve }] }))
        }
    }
    #[test]
    fn merge_passes_two_curve_only_inputs_without_raster() {
        let mut graph = composition_core::Graph::new();
        let merge = graph.add(NodeOp::merge_default(), "Merge").unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame: 1, canvas: (8, 8) };
        let packet = MergeKernel.evaluate(graph.node(merge).unwrap(), 0, request, &CurvesOnlyInputs).unwrap();
        assert!(packet.channel(RASTER_CHANNEL).is_none());
        let Some(Channel::Curves(values)) = packet.channel(CURVES_CHANNEL) else { panic!("merged curve channel missing"); };
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].name, "source_1");
        assert_eq!(values[1].name, "source_0");
    }
    struct MixedRasterAndCurveInputs;
    impl UpstreamRequests for MixedRasterAndCurveInputs {
        fn input(&self, slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            let mut packet = Packet::new();
            let color = if slot == 0 { [0.5, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 0.5, 1.0] };
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight(color); (request.region.width * request.region.height) as usize])?))?;
            packet.insert(CURVE_CHANNEL, Channel::Curve(std::sync::Arc::new(composition_core::PolyData { name: format!("mixed_{slot}"), ..Default::default() })))?;
            packet.set_raster_info(RasterInfo::new(RasterFormat::rgba32f(Some([2, 2])), [2, 2])?)?;
            Ok(std::sync::Arc::new(packet))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> {
            let mut desc = raster_output("mixed", RasterFormat::rgba32f(Some([2, 2])));
            desc.channels.push(ChannelDescription { name: CURVE_CHANNEL.into(), contract: ChannelContract::Curve });
            Ok(Some(desc))
        }
    }
    #[test]
    fn merge_preserves_mixed_raster_and_curve_inputs() {
        let mut graph = composition_core::Graph::new();
        let merge = graph.add(NodeOp::merge_default(), "Merge").unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 2, height: 2 }, frame: 1, canvas: (2, 2) };
        let packet = MergeKernel.evaluate(graph.node(merge).unwrap(), 0, request, &MixedRasterAndCurveInputs).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels.len(), 4);
        let Some(Channel::Curves(curves)) = packet.channel(CURVES_CHANNEL) else { panic!("merged curves missing"); };
        assert_eq!(curves.len(), 2);
        assert_eq!(curves[0].name, "mixed_1");
        assert_eq!(curves[1].name, "mixed_0");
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
