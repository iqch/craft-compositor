#![forbid(unsafe_code)]

use composition_core::{Node, NodeOp, Pixel, RasterInfo};
use composition_node_api::{raster_output, packet_size, Channel, ChannelContract, NodeKernel, OutputDescription, Packet, Raster, RasterFormat, Region, RenderRequest, UpstreamRequests, RASTER_CHANNEL, RASTER_INFO_CHANNEL, DIRTY_CHANNEL};

pub struct PanKernel;

pub fn unmap_point(point: [f32; 2], zoom_origin: [f32; 2], zoom: f32, move_by: [f32; 2]) -> [f32; 2] {
    let scale = 2.0_f32.powf(zoom);
    [zoom_origin[0] + (point[0] - move_by[0] - zoom_origin[0]) / scale, zoom_origin[1] + (point[1] - move_by[1] - zoom_origin[1]) / scale]
}

fn source_dimensions(output: &OutputDescription) -> Option<[u32; 2]> {
    output.channels.iter().find_map(|channel| match &channel.contract {
        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions,
        _ => None,
    })
}

fn sample(raster: &Raster, x: i64, y: i64, source: [u32; 2], crop: Option<[u32; 4]>) -> Pixel {
    if crop.is_some_and(|[left, top, right, bottom]| x < i64::from(left) || y < i64::from(top) || x >= i64::from(right) || y >= i64::from(bottom)) { return Pixel::from_straight([0.0; 4]); }
    if x < 0 || y < 0 || x >= i64::from(source[0]) || y >= i64::from(source[1]) || x < i64::from(raster.region.x) || y < i64::from(raster.region.y) || x >= i64::from(raster.region.x + raster.region.width) || y >= i64::from(raster.region.y + raster.region.height) {
        return Pixel::from_straight([0.0; 4]);
    }
    raster.pixels[(y as u32 - raster.region.y) as usize * raster.region.width as usize + (x as u32 - raster.region.x) as usize]
}

fn filtered(raster: &Raster, source: [u32; 2], coordinate: [f32; 2], crop: Option<[u32; 4]>) -> Pixel {
    let x0 = coordinate[0].floor() as i64;
    let y0 = coordinate[1].floor() as i64;
    let tx = coordinate[0] - x0 as f32;
    let ty = coordinate[1] - y0 as f32;
    let p00 = sample(raster, x0, y0, source, crop);
    let p10 = sample(raster, x0 + 1, y0, source, crop);
    let p01 = sample(raster, x0, y0 + 1, source, crop);
    let p11 = sample(raster, x0 + 1, y0 + 1, source, crop);
    let mut rgba = [0.0; 4];
    for channel in 0..4 {
        rgba[channel] = p00.rgba[channel] * (1.0 - tx) * (1.0 - ty) + p10.rgba[channel] * tx * (1.0 - ty) + p01.rgba[channel] * (1.0 - tx) * ty + p11.rgba[channel] * tx * ty;
    }
    Pixel { rgba }
}


fn map_edge(edge: f32, origin: f32, scale: f32, movement: f32) -> f32 {
    origin + (edge - origin) * scale + movement
}

fn transformed_crop(crop: Option<[u32; 4]>, dimensions: [u32; 2], origin: [f32; 2], zoom_stops: f32, movement: [f32; 2]) -> Option<[u32; 4]> {
    if crop.is_none() && zoom_stops == 0.0 && movement == [0.0, 0.0] { return None; }
    let [left, top, right, bottom] = crop.unwrap_or([0, 0, dimensions[0], dimensions[1]]);
    let scale = 2.0_f32.powf(zoom_stops);
    let x0 = map_edge(left as f32, origin[0], scale, movement[0]);
    let x1 = map_edge(right as f32, origin[0], scale, movement[0]);
    let y0 = map_edge(top as f32, origin[1], scale, movement[1]);
    let y1 = map_edge(bottom as f32, origin[1], scale, movement[1]);
    let left = x0.min(x1).floor().clamp(0.0, dimensions[0] as f32) as u32;
    let top = y0.min(y1).floor().clamp(0.0, dimensions[1] as f32) as u32;
    let right = x0.max(x1).ceil().clamp(0.0, dimensions[0] as f32) as u32;
    let bottom = y0.max(y1).ceil().clamp(0.0, dimensions[1] as f32) as u32;
    (left < right && top < bottom).then_some([left, top, right, bottom])
}

impl NodeKernel for PanKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        let NodeOp::Pan { zoom_origin, zoom, zoom_neutral, move_by } = &node.op else { return Err("Pan kernel received another node type".into()); };
        if output != 0 || node.inputs.first().and_then(|id| *id).is_none() { return Err("Pan requires one connected raster input and output 0".into()); }
        let size_from_contract = upstream.input_output_description(0)?.as_ref().and_then(source_dimensions);
        let mut probe = None;
        let dimensions = if let Some(dimensions) = size_from_contract {
            dimensions
        } else {
            let first = upstream.input(0, RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..request })?;
            let dimensions = packet_size(&first).unwrap_or([request.canvas.0, request.canvas.1]);
            probe = Some(first);
            dimensions
        };
        if dimensions[0] == 0 || dimensions[1] == 0 { return Err("Pan input has zero raster dimensions".into()); }
        let zoom_stops = *zoom - *zoom_neutral;
        let left = request.region.x as f32 + 0.5;
        let top = request.region.y as f32 + 0.5;
        let right = request.region.x as f32 + request.region.width as f32 - 0.5;
        let bottom = request.region.y as f32 + request.region.height as f32 - 0.5;
        let corner_a = unmap_point([left, top], *zoom_origin, zoom_stops, *move_by);
        let corner_b = unmap_point([right, bottom], *zoom_origin, zoom_stops, *move_by);
        let sx0 = ((corner_a[0].min(corner_b[0]) - 0.5).floor() as i64).max(0);
        let sy0 = ((corner_a[1].min(corner_b[1]) - 0.5).floor() as i64).max(0);
        let sx1 = ((corner_a[0].max(corner_b[0]) - 0.5).floor() as i64 + 1).min(i64::from(dimensions[0]) - 1);
        let sy1 = ((corner_a[1].max(corner_b[1]) - 0.5).floor() as i64 + 1).min(i64::from(dimensions[1]) - 1);
        let input = if sx0 <= sx1 && sy0 <= sy1 {
            let region = Region { x: sx0 as u32, y: sy0 as u32, width: (sx1 - sx0 + 1) as u32, height: (sy1 - sy0 + 1) as u32 };
            Some(upstream.input(0, RenderRequest { region, frame: request.frame, canvas: (dimensions[0], dimensions[1]) })?)
        } else if let Some(probe) = probe { Some(probe) } else {
            Some(upstream.input(0, RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame: request.frame, canvas: (dimensions[0], dimensions[1]) })?)
        };
        let raster = input.as_ref().and_then(|p| p.channel(RASTER_CHANNEL).or_else(|| p.channel("RGBA"))).map(|channel| match channel { Channel::Raster(raster) => Ok(raster), _ => Err("Pan input raster channel has incorrect type") }).transpose()?;
        let crop = input.as_ref().and_then(|packet| packet.raster_info()).and_then(|info| info.crop_bounds);
        let mut pixels = Vec::new();
        if let Some(raster) = raster {
            let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Pan ROI pixel count overflow")?;
            pixels.reserve(count);
            for y in request.region.y..request.region.y + request.region.height {
                for x in request.region.x..request.region.x + request.region.width {
                    let unscaled = unmap_point([x as f32 + 0.5, y as f32 + 0.5], *zoom_origin, zoom_stops, *move_by);
                    pixels.push(filtered(raster, dimensions, [unscaled[0] - 0.5, unscaled[1] - 0.5], crop));
                }
            }
        }
        let mut result = Packet::new();
        if let Some(input) = &input {
            for (name, channel) in input.channels() {
                if name != RASTER_CHANNEL && name != "RGBA" && name != RASTER_INFO_CHANNEL && name != DIRTY_CHANNEL {
                    let transformed = match channel {
                        Channel::Curve(curve) => Channel::Curve(std::sync::Arc::new(curve.transformed(*zoom_origin, 2.0_f32.powf(zoom_stops), *move_by)?)),
                        Channel::Curves(curves) => Channel::Curves(std::sync::Arc::new(curves.iter().map(|curve| curve.transformed(*zoom_origin, 2.0_f32.powf(zoom_stops), *move_by)).collect::<Result<Vec<_>, _>>()?)),
                        _ => channel.clone(),
                    };
                    result.insert(name.clone(), transformed)?;
                }
            }
        }
        if raster.is_some() { result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?; }
        let mut info = input.as_ref().and_then(|packet| packet.raster_info()).cloned().unwrap_or(RasterInfo::new(RasterFormat::rgba32f(Some(dimensions)), dimensions)?);
        info.format.dimensions = Some(dimensions);
        info.crop_bounds = transformed_crop(crop, dimensions, *zoom_origin, zoom_stops, *move_by);
        if raster.is_some() || input.as_ref().and_then(|p| p.raster_info()).is_some() { result.set_raster_info(info)?; }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_inverse_mapping_and_zero_identity() {
        assert_eq!(unmap_point([13.0, 7.0], [0.0, 0.0], 0.0, [0.0, 0.0]), [13.0, 7.0]);
        assert_eq!(unmap_point([12.0, 5.0], [0.0, 0.0], 1.0, [2.0, 1.0]), [5.0, 2.0]);
        let NodeOp::Pan { zoom, zoom_neutral, .. } = NodeOp::pan_default() else { unreachable!() };
        assert_eq!(unmap_point([13.0, 7.0], [0.0, 0.0], zoom - zoom_neutral, [0.0, 0.0]), [13.0, 7.0]);
        assert_eq!(unmap_point([12.0, 5.0], [0.0, 0.0], 2.0 - zoom_neutral, [2.0, 1.0]), [5.0, 2.0]);
    }

    #[test]
    fn crop_samples_are_transparent_outside_the_source_rectangle() {
        let region = Region { x: 0, y: 0, width: 3, height: 2 };
        let raster = Raster::new(region, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 6]).unwrap();
        let crop = Some([1, 0, 3, 2]);
        assert_eq!(filtered(&raster, [3, 2], [0.0, 0.0], crop).rgba, [0.0; 4]);
        assert_eq!(filtered(&raster, [3, 2], [1.0, 0.0], crop).rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(filtered(&raster, [3, 2], [0.5, 0.0], crop).rgba, [0.5, 0.0, 0.0, 0.5]);
    }

    struct CroppedInput;

    impl UpstreamRequests for CroppedInput {
        fn input(&self, _slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            let mut packet = Packet::new();
            let count = request.region.width as usize * request.region.height as usize;
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); count])?))?;
            let mut info = RasterInfo::new(RasterFormat::rgba32f(Some([4, 4])), [4, 4])?;
            info.crop_bounds = Some([1, 1, 3, 3]);
            packet.set_raster_info(info)?;
            Ok(std::sync::Arc::new(packet))
        }

        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }

        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> {
            Ok(Some(raster_output("raster", RasterFormat::rgba32f(Some([4, 4])))))
        }
    }

    #[test]
    fn pan_kernel_propagates_cropped_raster_info_and_masks_samples() {
        let mut graph = composition_core::Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Source").unwrap();
        let pan = graph.add(NodeOp::Pan { zoom_origin: [0.0, 0.0], zoom: 0.0, zoom_neutral: 0.0, move_by: [1.0, 0.0] }, "Pan").unwrap();
        graph.connect(source, pan, 0).unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 4, height: 4 }, frame: 1, canvas: (4, 4) };
        let result = PanKernel.evaluate(graph.node(pan).unwrap(), 0, request, &CroppedInput).unwrap();
        assert_eq!(result.raster_info().unwrap().crop_bounds, Some([2, 1, 4, 3]));
        let raster = result.raster(RASTER_CHANNEL).unwrap();
        assert_eq!(raster.pixels[1 * 4 + 1].rgba, [0.0; 4]);
        assert_eq!(raster.pixels[1 * 4 + 2].rgba, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn crop_bounds_move_and_scale_with_pan() {
        assert_eq!(transformed_crop(Some([1, 2, 4, 5]), [8, 8], [0.0, 0.0], 0.0, [2.0, -1.0]), Some([3, 1, 6, 4]));
        assert_eq!(transformed_crop(Some([1, 2, 4, 5]), [8, 8], [0.0, 0.0], 1.0, [-1.0, -2.0]), Some([1, 2, 7, 8]));
        assert_eq!(transformed_crop(None, [8, 8], [0.0, 0.0], 0.0, [0.0, 0.0]), None);
        assert_eq!(transformed_crop(None, [8, 8], [0.0, 0.0], 0.0, [-3.0, 0.0]), Some([0, 0, 5, 8]));
        assert_eq!(transformed_crop(Some([1, 2, 4, 5]), [8, 8], [0.0, 0.0], 0.0, [100.0, 0.0]), None);
    }

    #[test]
    fn bilinear_interpolation_handles_transparent_outside_pixels() {
        let raster = Raster::new(Region { x: 0, y: 0, width: 1, height: 1 }, vec![Pixel::from_straight([1.0, 0.5, 0.0, 1.0])]).unwrap();
        assert_eq!(filtered(&raster, [1, 1], [0.0, 0.0], None).rgba, [1.0, 0.5, 0.0, 1.0]);
        assert_eq!(filtered(&raster, [1, 1], [1.0, 0.0], None).rgba, [0.0; 4]);
        let half = filtered(&raster, [1, 1], [0.5, 0.0], None);
        assert_eq!(half.rgba, [0.5, 0.25, 0.0, 0.5]);
    }
}
