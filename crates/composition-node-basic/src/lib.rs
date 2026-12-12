#![forbid(unsafe_code)]

mod data_nodes;

use composition_core::{FitAlign, FitBorderMode, FitMode, InterpolationMode, Node, NodeOp, Pixel};
use composition_node_api::{
    packet_size, raster_output, Channel, ChannelContract, DirtyStamp, NodeKernel, OutputDescription, Packet, Raster, RasterFormat,
    RenderRequest, UpstreamRequests, RASTER_CHANNEL,
};

mod drawing;

/// Render authored PolyCurve geometry directly in the output region, with no source raster resampling.
pub fn render_polycurve_affine(op:&NodeOp,region:composition_node_api::Region,forward:composition_core::Matrix3)->Result<Vec<Pixel>,String> {
    drawing::render_polycurve_affine(op,region,forward)
}
mod curve_fields;
mod nurbs_raster;
mod patterns;
mod particles;

pub struct BasicKernel;

fn make_crop_info(dimensions: [u32; 2]) -> Result<composition_core::RasterInfo, String> {
    composition_core::RasterInfo::new(RasterFormat::rgba32f(Some(dimensions)), dimensions)
}

fn over(foreground: Pixel, background: Pixel) -> Pixel {
    Pixel { rgba: [
        foreground.rgba[0] + background.rgba[0] * (1.0 - foreground.rgba[3]),
        foreground.rgba[1] + background.rgba[1] * (1.0 - foreground.rgba[3]),
        foreground.rgba[2] + background.rgba[2] * (1.0 - foreground.rgba[3]),
        foreground.rgba[3] + background.rgba[3] * (1.0 - foreground.rgba[3]),
    ] }
}

fn generate_checkerboard_pixel(x: u32, y: u32, cell_size: f32, color_a: [f32; 4], color_b: [f32; 4]) -> Pixel {
    let tile_x = (x as f32 / cell_size).floor() as i64;
    let tile_y = (y as f32 / cell_size).floor() as i64;
    let color = if (tile_x + tile_y).rem_euclid(2) == 0 { color_a } else { color_b };
    Pixel::from_straight(color)
}

fn latest_dirty(a: Option<DirtyStamp>, b: Option<DirtyStamp>) -> Option<DirtyStamp> {
    match (a, b) {
        (Some(left), Some(right)) => Some(if (left.timestamp_unix_ns, left.revision) >= (right.timestamp_unix_ns, right.revision) { left } else { right }),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn small_probe_request(frame: i32, canvas: (u32, u32)) -> RenderRequest {
    RenderRequest { region: composition_node_api::Region { x: 0, y: 0, width: 1, height: 1 }, frame, canvas }
}

fn copy_metadata_from(source: &Packet, target: &mut Packet) -> Result<(), String> {
    for (name, value) in source.channels() {
        if name == RASTER_CHANNEL || name == composition_node_api::SIZE_CHANNEL || name == composition_node_api::RASTER_INFO_CHANNEL || name == composition_node_api::DIRTY_CHANNEL {
            continue;
        }
        if target.channel(name).is_none() {
            target.copy_channel_from(name, source, name)?;
        }
    }
    Ok(())
}

fn align_offset(extra: f32, align: FitAlign) -> f32 {
    match align {
        FitAlign::Start => 0.0,
        FitAlign::Center => extra * 0.5,
        FitAlign::End => extra,
    }
}

#[derive(Clone, Copy)]
struct FitLayout {
    scale_x: f32,
    scale_y: f32,
    offset_x: f32,
    offset_y: f32,
    clip_to_bounds: bool,
    source: [u32; 2],
}

fn fit_layout(mode: FitMode, align: FitAlign, source: [u32; 2], target: [u32; 2]) -> FitLayout {
    let sw = source[0] as f32;
    let sh = source[1] as f32;
    let tw = target[0] as f32;
    let th = target[1] as f32;
    match mode {
        FitMode::Fit => {
            let scale = (tw / sw).min(th / sh);
            FitLayout {
                scale_x: scale,
                scale_y: scale,
                offset_x: align_offset(tw - sw * scale, align),
                offset_y: align_offset(th - sh * scale, align),
                clip_to_bounds: true,
                source,
            }
        }
        FitMode::Fill => FitLayout { scale_x: tw / sw, scale_y: th / sh, offset_x: 0.0, offset_y: 0.0, clip_to_bounds: false, source },
        FitMode::Unscaled => FitLayout { scale_x: 1.0, scale_y: 1.0, offset_x: 0.0, offset_y: 0.0, clip_to_bounds: true, source },
        FitMode::VFit => {
            let scale = th / sh;
            FitLayout {
                scale_x: scale,
                scale_y: scale,
                offset_x: align_offset(tw - sw * scale, align),
                offset_y: 0.0,
                clip_to_bounds: false,
                source,
            }
        }
        FitMode::HFit => {
            let scale = tw / sw;
            FitLayout {
                scale_x: scale,
                scale_y: scale,
                offset_x: 0.0,
                offset_y: align_offset(th - sh * scale, align),
                clip_to_bounds: false,
                source,
            }
        }
    }
}

/// Maps half-open source Crop edges through the same affine transform used
/// to sample the source pixels. Bounds are raster metadata, not a tile ROI.
fn transform_crop_bounds(crop: [u32; 4], layout: FitLayout, target: [u32; 2]) -> Option<[u32; 4]> {
    let edge_x = |value: u32| (value as f32 * layout.scale_x + layout.offset_x).clamp(0.0, target[0] as f32);
    let edge_y = |value: u32| (value as f32 * layout.scale_y + layout.offset_y).clamp(0.0, target[1] as f32);
    let result = [edge_x(crop[0]).floor() as u32, edge_y(crop[1]).floor() as u32,
        edge_x(crop[2]).ceil() as u32, edge_y(crop[3]).ceil() as u32];
    (result[0] < result[2] && result[1] < result[3]).then_some(result)
}

fn source_position(layout: FitLayout, x: u32, y: u32, border: FitBorderMode) -> Option<(f32, f32)> {
    let dx = x as f32 + 0.5;
    let dy = y as f32 + 0.5;
    let active_width = layout.source[0] as f32 * layout.scale_x;
    let active_height = layout.source[1] as f32 * layout.scale_y;
    if layout.clip_to_bounds && border == FitBorderMode::Color {
        if dx < layout.offset_x || dx >= layout.offset_x + active_width || dy < layout.offset_y || dy >= layout.offset_y + active_height {
            return None;
        }
    }
    let sx = (dx - layout.offset_x) / layout.scale_x - 0.5;
    let sy = (dy - layout.offset_y) / layout.scale_y - 0.5;
    Some((sx, sy))
}

fn map_border_coordinate(value: i32, limit: u32, border: FitBorderMode) -> Option<u32> {
    let limit = limit as i32;
    if limit <= 0 { return None; }
    match border {
        FitBorderMode::Color if !(0..limit).contains(&value) => None,
        FitBorderMode::Color => Some(value as u32),
        FitBorderMode::Clamp => Some(value.clamp(0, limit - 1) as u32),
        FitBorderMode::Periodic => Some(value.rem_euclid(limit) as u32),
    }
}

fn sample_lookup(raster: &Raster, source_size: [u32; 2], x: i32, y: i32, border: FitBorderMode, fallback: Pixel) -> Pixel {
    let Some(x) = map_border_coordinate(x, source_size[0], border) else { return fallback; };
    let Some(y) = map_border_coordinate(y, source_size[1], border) else { return fallback; };
    if x < raster.region.x || x >= raster.region.x.saturating_add(raster.region.width) || y < raster.region.y || y >= raster.region.y.saturating_add(raster.region.height) {
        return fallback;
    }
    raster.pixels[(y - raster.region.y) as usize * raster.region.width as usize + (x - raster.region.x) as usize]
}

fn tap_bounds(sx: f32, sy: f32, interpolation: InterpolationMode) -> (i32, i32, i32, i32) {
    match interpolation {
        InterpolationMode::NearestPoint => {
            let x = sx.round() as i32;
            let y = sy.round() as i32;
            (x, x, y, y)
        }
        InterpolationMode::Bilinear => {
            let x = sx.floor() as i32;
            let y = sy.floor() as i32;
            (x, x.saturating_add(1), y, y.saturating_add(1))
        }
        InterpolationMode::Bicubic => {
            let x = sx.floor() as i32;
            let y = sy.floor() as i32;
            (x.saturating_sub(1), x.saturating_add(2), y.saturating_sub(1), y.saturating_add(2))
        }
    }
}

fn add_weighted(pixel: &mut [f32; 4], sample: Pixel, weight: f32) {
    for (target, source) in pixel.iter_mut().zip(sample.rgba) {
        *target += source * weight;
    }
}

fn cubic_weight(distance: f32) -> f32 {
    let x = distance.abs();
    if x < 1.0 {
        1.5 * x * x * x - 2.5 * x * x + 1.0
    } else if x < 2.0 {
        -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0
    } else {
        0.0
    }
}

fn sample_pixel(raster: &Raster, source_size: [u32; 2], sx: f32, sy: f32, border: FitBorderMode, interpolation: InterpolationMode, fallback: Pixel) -> Pixel {
    match interpolation {
        InterpolationMode::NearestPoint => sample_lookup(raster, source_size, sx.round() as i32, sy.round() as i32, border, fallback),
        InterpolationMode::Bilinear => {
            let x0 = sx.floor();
            let y0 = sy.floor();
            let fx = sx - x0;
            let fy = sy - y0;
            let x0 = x0 as i32;
            let y0 = y0 as i32;
            let p00 = sample_lookup(raster, source_size, x0, y0, border, fallback);
            let p10 = sample_lookup(raster, source_size, x0 + 1, y0, border, fallback);
            let p01 = sample_lookup(raster, source_size, x0, y0 + 1, border, fallback);
            let p11 = sample_lookup(raster, source_size, x0 + 1, y0 + 1, border, fallback);
            let mut rgba = [0.0; 4];
            add_weighted(&mut rgba, p00, (1.0 - fx) * (1.0 - fy));
            add_weighted(&mut rgba, p10, fx * (1.0 - fy));
            add_weighted(&mut rgba, p01, (1.0 - fx) * fy);
            add_weighted(&mut rgba, p11, fx * fy);
            Pixel { rgba }
        }
        InterpolationMode::Bicubic => {
            let base_x = sx.floor() as i32;
            let base_y = sy.floor() as i32;
            let mut rgba = [0.0; 4];
            for oy in -1..=2 {
                let weight_y = cubic_weight(sy - (base_y + oy) as f32);
                if weight_y == 0.0 {
                    continue;
                }
                for ox in -1..=2 {
                    let weight_x = cubic_weight(sx - (base_x + ox) as f32);
                    if weight_x == 0.0 {
                        continue;
                    }
                    let weight = weight_x * weight_y;
                    let sample = sample_lookup(raster, source_size, base_x + ox, base_y + oy, border, fallback);
                    add_weighted(&mut rgba, sample, weight);
                }
            }
            Pixel { rgba }
        }
    }
}

fn description_size(description: &OutputDescription) -> Option<[u32; 2]> {
    description.channels.iter().find_map(|channel| {
        if channel.name == RASTER_CHANNEL {
            match &channel.contract {
                ChannelContract::Raster(format) => format.dimensions,
                _ => None,
            }
        } else {
            None
        }
    })
}

fn fit_target_size(node: &Node, upstream: &dyn UpstreamRequests, request: RenderRequest, width: u32, height: u32) -> Result<([u32; 2], Option<Packet>), String> {
    if node.inputs.get(1).and_then(|input| *input).is_none() {
        return Ok(([width, height], None));
    }
    if let Some(description) = upstream.input_output_description(1)? {
        if let Some(size) = description_size(&description) {
            return Ok((size, None));
        }
    }
    let probe = upstream.input(1, small_probe_request(request.frame, request.canvas))?;
    if let Some(size) = packet_size(&probe) {
        return Ok((size, Some((*probe).clone())));
    }
    if let Ok(raster) = probe.raster(RASTER_CHANNEL).or_else(|_| probe.raster("RGBA")) {
        return Ok(([raster.region.width, raster.region.height], Some((*probe).clone())));
    }
    Ok(([width, height], Some((*probe).clone())))
}

impl NodeKernel for BasicKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        let format = match &node.op {
            NodeOp::Background { width, height, .. } | NodeOp::Checkerboard { width, height, .. } | NodeOp::Fit { width, height, .. } => RasterFormat::rgba32f(Some([*width, *height])),
            NodeOp::Pattern { settings } | NodeOp::VectorField { settings, .. } => RasterFormat::rgba32f(Some([settings.width, settings.height])),
            _ => node.op.generator_options().map(|options| RasterFormat::rgba32f(Some([options.width, options.height]))).unwrap_or_else(|| RasterFormat::rgba32f(None)),
        };
        node.outputs.iter().enumerate().map(|(index, port)| {
            let mut description = if matches!(&node.op, NodeOp::ParticleEmit { .. } | NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. }) { OutputDescription { name: port.name.clone(), channels: vec![composition_node_api::ChannelDescription { name: composition_node_api::PARTICLES_CHANNEL.into(), contract: ChannelContract::Particles }] } } else if matches!(&node.op, NodeOp::Point { .. }) || (index == 1 && matches!(&node.op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. })) { OutputDescription { name: port.name.clone(), channels: Vec::new() } } else { raster_output(&port.name, format.clone()) };
            if matches!(&node.op, NodeOp::ParticleRender { .. }) { description.channels.push(composition_node_api::ChannelDescription { name: composition_node_api::PARTICLES_CHANNEL.into(), contract: ChannelContract::Particles }); }
            if let NodeOp::Point { points } = &node.op {
                for point in points {
                    description.channels.push(composition_node_api::ChannelDescription { name: point.name.clone(), contract: ChannelContract::PointRgba });
                }
            }
            let channel = match &node.op {
                NodeOp::PolyCurve { .. } => Some((composition_node_api::CURVE_CHANNEL, ChannelContract::Curve)),
                NodeOp::SdfMeta { .. } if index == 1 => Some((composition_node_api::CURVES_CHANNEL, ChannelContract::Curves)),
                NodeOp::Ramp { .. } => Some((composition_node_api::RAMP_CHANNEL, ChannelContract::Ramp)),
                _ => None,
            };
            if let Some((name, contract)) = channel { description.channels.push(composition_node_api::ChannelDescription { name: name.into(), contract }); }
            if let NodeOp::PolyCurve { curve, curve_source, .. } = &node.op {
                if *curve_source != composition_core::CurveSource::Input { for (name, _) in curve.spline_channels() { description.channels.push(composition_node_api::ChannelDescription { name: name.into(), contract: ChannelContract::Spline }); } }
            }
            description
        }).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        if matches!(&node.op, NodeOp::ParticleEmit { .. } | NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. } | NodeOp::ParticleRender { .. }) { return particles::evaluate(node, request, upstream); }
        if matches!(&node.op, NodeOp::DataFilter { .. } | NodeOp::DataMerge { .. } | NodeOp::Point { .. }) { return data_nodes::evaluate(node, request, upstream); }
        if matches!(&node.op, NodeOp::PolyCurve { .. }) && output == 1 { return drawing::curve_data(node, request, upstream); }
        if matches!(&node.op, NodeOp::SdfMeta { .. } | NodeOp::CurveRegion { .. }) { return curve_fields::evaluate(node, output, request, upstream); }
        if output != 0 && !matches!(&node.op, NodeOp::Placeholder { .. }) {
            return Err(format!("basic node {} has no implementation for output {output}", node.id));
        }
        let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("raster pixel count overflow")?;
        match &node.op {
            NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. } => drawing::evaluate(node, request, upstream),
            NodeOp::Pattern { .. } | NodeOp::VectorField { .. } => patterns::render(node, request),
            NodeOp::Displace { .. } => patterns::displace(node, request, upstream),
            NodeOp::Blur { radius } => {
                let size = upstream.input_output_description(0)?.and_then(|d|d.channels.into_iter().find_map(|c|match c.contract {ChannelContract::Raster(f) if c.name==RASTER_CHANNEL=>f.dimensions,_=>None})).unwrap_or([request.canvas.0,request.canvas.1]);
                let n=radius.ceil() as u32;let sigma=(*radius/3.0).max(0.1);
                let region=composition_node_api::Region{x:request.region.x.saturating_sub(n),y:request.region.y.saturating_sub(n),width:0,height:0};
                let region=composition_node_api::Region{width:request.region.x.saturating_add(request.region.width).saturating_add(n).min(size[0]).saturating_sub(region.x),height:request.region.y.saturating_add(request.region.height).saturating_add(n).min(size[1]).saturating_sub(region.y),..region};
                let source=upstream.input_image(0,RenderRequest{region,canvas:(size[0],size[1]),..request})?;
                let raster=source.raster(RASTER_CHANNEL).or_else(|_|source.raster("RGBA"))?;
                let crop=source.raster_info().and_then(|i|i.crop_bounds);
                let clear=Pixel{rgba:[0.0;4]};
                let sample=|x:i64,y:i64|{if x<0||y<0{return clear;}let (x,y)=(x as u32,y as u32);if crop.is_some_and(|b|x<b[0]||y<b[1]||x>=b[2]||y>=b[3])||x<raster.region.x||y<raster.region.y||x>=raster.region.x+raster.region.width||y>=raster.region.y+raster.region.height{return clear;}raster.pixels[((y-raster.region.y)*raster.region.width+x-raster.region.x) as usize]};
                let n=n as i64;let mut weights:Vec<f32>=(-n..=n).map(|i|(-0.5*(i as f32/sigma).powi(2)).exp()).collect();let sum:f32=weights.iter().sum();for w in &mut weights{*w/=sum;}
                let mut horizontal=Vec::new();let rows=request.region.height as usize+2*n as usize;let width=request.region.width as usize;
                for y in 0..rows {for x in 0..width{let mut p=clear;for (i,w) in weights.iter().enumerate(){let q=sample(request.region.x as i64+x as i64+i as i64-n,request.region.y as i64+y as i64-n);for k in 0..4{p.rgba[k]+=q.rgba[k]*w;}}horizontal.push(p);}}
                let mut pixels=Vec::with_capacity(count);for y in 0..request.region.height as usize{for x in 0..width{let mut p=clear;for (i,w) in weights.iter().enumerate(){let q=horizontal[(y+i)*width+x];for k in 0..4{p.rgba[k]+=q.rgba[k]*w;}}pixels.push(p);}}
                let mut packet=(*source).clone();packet.upsert(RASTER_CHANNEL,Channel::Raster(Raster::new(request.region,pixels)?))?;let mut info=source.raster_info().cloned().unwrap_or(make_crop_info(size)?);info.crop_bounds=None;packet.set_raster_info(info)?;Ok(packet)
            },
            NodeOp::Crop { x, y, width, height } => {
                let source = upstream.input(0, request)?;
                let mut packet = (*source).clone();
                let dimensions = packet_size(&packet).unwrap_or([request.canvas.0, request.canvas.1]);
                let [canvas_width, canvas_height] = dimensions;
                let right = if *width == 0 { canvas_width } else { x.saturating_add(*width).min(canvas_width) };
                let bottom = if *height == 0 { canvas_height } else { y.saturating_add(*height).min(canvas_height) };
                if *x >= right || *y >= bottom { return Err(format!("Crop {} is outside its {}x{} raster", node.id, canvas_width, canvas_height)); }
                let bounds = if let Some(info) = packet.raster_info().and_then(|info| info.crop_bounds) {
                    [(*x).max(info[0]), (*y).max(info[1]), right.min(info[2]), bottom.min(info[3])]
                } else { [*x, *y, right, bottom] };
                if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] { return Err(format!("Crop {} has no overlap with upstream crop", node.id)); }
                let mut info = packet.raster_info().cloned().unwrap_or(make_crop_info(dimensions)?);
                info.crop_bounds = Some(bounds);
                packet.set_raster_info(info)?;
                Ok(packet)
            }
            NodeOp::Placeholder { .. } => {
                if node.inputs.first().and_then(|source| *source).is_some() {
                    return Ok((*upstream.input(0, request)?).clone());
                }
                let mut packet = Packet::new();
                packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight([0.0, 0.0, 0.0, 0.0]); count])?))?;
                Ok(packet)
            }
            NodeOp::Background { rgba, .. } | NodeOp::Solid { rgba } => {
                let generated = vec![Pixel::from_straight(*rgba); count];
                let packet = if node.inputs.first().and_then(|source| *source).is_some() {
                    let incoming = upstream.input(0, request)?;
                    let image = incoming.raster(RASTER_CHANNEL).or_else(|_| incoming.raster("RGBA"))?;
                    if image.region != request.region {
                        return Err(format!("basic node {} requires a raster covering the requested region", node.id));
                    }
                    let composited: Vec<Pixel> = generated.into_iter().zip(image.pixels.iter().copied()).map(|(foreground, background)| over(foreground, background)).collect();
                    let mut packet = Packet::new();
                    copy_metadata_from(&incoming, &mut packet)?;
                    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, composited)?))?;
                    if let Some(stamp) = incoming.dirty() {
                        packet.set_dirty(stamp);
                    }
                    packet
                } else {
                    let mut packet = Packet::new();
                    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, generated)?))?;
                    packet
                };
                Ok(packet)
            }
            NodeOp::Checkerboard { color_a, color_b, cell_size, .. } => {
                let mut generated = Vec::with_capacity(count);
                for local_y in 0..request.region.height {
                    let y = request.region.y + local_y;
                    for local_x in 0..request.region.width {
                        let x = request.region.x + local_x;
                        generated.push(generate_checkerboard_pixel(x, y, *cell_size, *color_a, *color_b));
                    }
                }
                let packet = if node.inputs.first().and_then(|source| *source).is_some() {
                    let incoming = upstream.input(0, request)?;
                    let image = incoming.raster(RASTER_CHANNEL).or_else(|_| incoming.raster("RGBA"))?;
                    if image.region != request.region {
                        return Err(format!("basic node {} requires a raster covering the requested region", node.id));
                    }
                    let composited: Vec<Pixel> = generated.into_iter().zip(image.pixels.iter().copied()).map(|(foreground, background)| over(foreground, background)).collect();
                    let mut packet = Packet::new();
                    copy_metadata_from(&incoming, &mut packet)?;
                    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, composited)?))?;
                    if let Some(stamp) = incoming.dirty() {
                        packet.set_dirty(stamp);
                    }
                    packet
                } else {
                    let mut packet = Packet::new();
                    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, generated)?))?;
                    packet
                };
                Ok(packet)
            }
            NodeOp::Fit { mode, align, border, bgcolor, interpolation, width, height } => {
                if node.inputs.first().and_then(|source| *source).is_none() {
                    return Err(format!("Fit node {} requires a raster on input 1", node.id));
                }
                let source_description = upstream.input_output_description(0)?;
                let mut source_probe: Option<std::sync::Arc<Packet>> = None;
                let source_size = if let Some(size) = source_description.as_ref().and_then(description_size) {
                    size
                } else {
                    let probe = upstream.input(0, small_probe_request(request.frame, request.canvas))?;
                    let size = packet_size(&probe).ok_or_else(|| format!("Fit node {} could not resolve input raster size", node.id))?;
                    source_probe = Some(probe);
                    size
                };
                if source_size[0] == 0 || source_size[1] == 0 {
                    return Err("Fit source dimensions must be positive".into());
                }
                let (target_size, secondary_packet) = fit_target_size(node, upstream, request, *width, *height)?;
                if target_size[0] == 0 || target_size[1] == 0 {
                    return Err("Fit target dimensions must be positive".into());
                }
                let layout = fit_layout(*mode, *align, source_size, target_size);
                let mut sampling_positions = Vec::with_capacity(count);
                let mut bounds: Option<(u32, u32, u32, u32)> = None;
                for local_y in 0..request.region.height {
                    let y = request.region.y + local_y;
                    for local_x in 0..request.region.width {
                        let x = request.region.x + local_x;
                        let position = source_position(layout, x, y, *border);
                        if let Some((sx, sy)) = position {
                            let (x0, x1, y0, y1) = tap_bounds(sx, sy, *interpolation);
                            for ty in y0..=y1 {
                                let Some(ty) = map_border_coordinate(ty, source_size[1], *border) else { continue; };
                                for tx in x0..=x1 {
                                    let Some(tx) = map_border_coordinate(tx, source_size[0], *border) else { continue; };
                                    bounds = Some(if let Some((left, top, right, bottom)) = bounds {
                                        (left.min(tx), top.min(ty), right.max(tx), bottom.max(ty))
                                    } else {
                                        (tx, ty, tx, ty)
                                    });
                                }
                            }
                        }
                        sampling_positions.push(position);
                    }
                }
                let source_packet = if let Some((left, top, right, bottom)) = bounds {
                    let region = composition_node_api::Region { x: left, y: top, width: right - left + 1, height: bottom - top + 1 };
                    Some(upstream.input(0, RenderRequest { region, frame: request.frame, canvas: (source_size[0], source_size[1]) })?)
                } else { source_probe };
                let raster = source_packet.as_ref().map(|packet| packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))).transpose()?;
                let fallback = Pixel::from_straight(*bgcolor);
                let mut pixels = Vec::with_capacity(count);
                for position in sampling_positions {
                    let value = match (position, raster) {
                        (Some((sx, sy)), Some(raster)) => sample_pixel(raster, source_size, sx, sy, *border, *interpolation, fallback),
                        _ => fallback,
                    };
                    pixels.push(value);
                }
                let mut packet = Packet::new();
                if let Some(source) = source_packet.as_ref() {
                    copy_metadata_from(source, &mut packet)?;
                    if let Some(source_info) = source.raster_info() {
                        let mut output_info = composition_core::RasterInfo::new(source_info.format.clone(), target_size)?;
                        output_info.crop_bounds = source_info.crop_bounds.and_then(|crop| transform_crop_bounds(crop, layout, target_size));
                        packet.set_raster_info(output_info)?;
                    }
                }
                packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
                if let Some(stamp) = latest_dirty(source_packet.as_ref().and_then(|source| source.dirty()), secondary_packet.as_ref().and_then(Packet::dirty)) {
                    packet.set_dirty(stamp);
                }
                Ok(packet)
            }
            _ => Err(format!("node {} is not handled by BasicKernel", node.id)),
        }
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;
    use composition_node_api::Region;

    #[test]
    fn unscaled_fit_uses_native_pixel_positions_and_clips_without_stretching() {
        let layout = fit_layout(FitMode::Unscaled, FitAlign::Start, [768, 768], [1280, 720]);
        assert_eq!(source_position(layout, 0, 0, FitBorderMode::Color), Some((0.0, 0.0)));
        assert_eq!(source_position(layout, 767, 719, FitBorderMode::Color), Some((767.0, 719.0)));
        assert_eq!(source_position(layout, 768, 200, FitBorderMode::Color), None);
        assert_eq!(transform_crop_bounds([40, 60, 200, 400], layout, [1280, 720]), Some([40, 60, 200, 400]));
    }

    #[test]
    fn fit_remaps_half_open_crop_edges_when_resizing_canvas() {
        let layout = fit_layout(FitMode::Fill, FitAlign::Center, [2, 2], [4, 2]);
        assert_eq!(transform_crop_bounds([1, 0, 2, 1], layout, [4, 2]), Some([2, 0, 4, 1]));
        let layout = fit_layout(FitMode::Fill, FitAlign::Center, [8, 8], [4, 4]);
        assert_eq!(transform_crop_bounds([1, 1, 7, 7], layout, [4, 4]), Some([0, 0, 4, 4]));
    }

    #[test]
    fn three_interpolation_modes_and_borders_sample_premultiplied_rgba() {
        let region = Region { x: 0, y: 0, width: 2, height: 2 };
        let raster = Raster::new(region, vec![
            Pixel::from_straight([1.0, 0.0, 0.0, 1.0]),
            Pixel::from_straight([0.0, 0.0, 1.0, 1.0]),
            Pixel::from_straight([0.0, 1.0, 0.0, 1.0]),
            Pixel::from_straight([1.0, 1.0, 1.0, 1.0]),
        ]).unwrap();
        let fallback = Pixel::from_straight([0.0, 0.0, 0.0, 0.0]);
        let nearest = sample_pixel(&raster, [2, 2], 0.2, 0.2, FitBorderMode::Clamp, InterpolationMode::NearestPoint, fallback);
        assert_eq!(nearest.straight(), [1.0, 0.0, 0.0, 1.0]);
        let bilinear = sample_pixel(&raster, [2, 2], 0.5, 0.5, FitBorderMode::Clamp, InterpolationMode::Bilinear, fallback);
        for color in &bilinear.rgba[..3] { assert!((*color - 0.5).abs() < 0.0001); }
        let b = sample_pixel(&raster, [2, 2], 0.25, 0.5, FitBorderMode::Clamp, InterpolationMode::Bilinear, fallback);
        let c = sample_pixel(&raster, [2, 2], 0.25, 0.5, FitBorderMode::Clamp, InterpolationMode::Bicubic, fallback);
        assert!((b.rgba[2] - c.rgba[2]).abs() > 0.001);
        let out_color = sample_pixel(&raster, [2, 2], -2.0, -2.0, FitBorderMode::Color, InterpolationMode::NearestPoint, fallback);
        assert_eq!(out_color.rgba, [0.0; 4]);
        let out_clamped = sample_pixel(&raster, [2, 2], -2.0, -2.0, FitBorderMode::Clamp, InterpolationMode::NearestPoint, fallback);
        assert_eq!(out_clamped.straight(), [1.0, 0.0, 0.0, 1.0]);
        let out_periodic = sample_pixel(&raster, [2, 2], 3.0, 0.0, FitBorderMode::Periodic, InterpolationMode::NearestPoint, fallback);
        assert_eq!(out_periodic.straight(), [0.0, 0.0, 1.0, 1.0]);
    }
}

#[cfg(test)]
mod interpolation_tests {
    use super::*;

    #[test]
    fn fit_uses_alignment_for_unequal_source_aspect_and_border_for_padding() {
        let source = [200, 100];
        let target = [100, 100];
        let start = fit_layout(FitMode::Fit, FitAlign::Start, source, target);
        let center = fit_layout(FitMode::Fit, FitAlign::Center, source, target);
        let end = fit_layout(FitMode::Fit, FitAlign::End, source, target);
        assert!(start.offset_y < center.offset_y && center.offset_y < end.offset_y);
        assert!(source_position(center, 0, 0, FitBorderMode::Color).is_none());
        assert!(source_position(center, 0, 0, FitBorderMode::Clamp).is_some());
        assert!(source_position(center, 0, 0, FitBorderMode::Periodic).is_some());
    }

    #[test]
    fn nearest_bilinear_and_bicubic_sample_in_premultiplied_space() {
        let region = composition_node_api::Region { x: 0, y: 0, width: 2, height: 2 };
        let raster = Raster::new(region, vec![
            Pixel::from_straight([1.0, 0.0, 0.0, 1.0]),
            Pixel::from_straight([0.0, 1.0, 0.0, 1.0]),
            Pixel::from_straight([0.0, 0.0, 1.0, 1.0]),
            Pixel::from_straight([1.0, 1.0, 1.0, 1.0]),
        ]).unwrap();
        let fallback = Pixel::from_straight([0.0; 4]);
        let nearest = sample_pixel(&raster, [2, 2], 0.49, 0.49, FitBorderMode::Clamp, InterpolationMode::NearestPoint, fallback);
        let linear = sample_pixel(&raster, [2, 2], 0.49, 0.49, FitBorderMode::Clamp, InterpolationMode::Bilinear, fallback);
        let cubic = sample_pixel(&raster, [2, 2], 0.49, 0.49, FitBorderMode::Clamp, InterpolationMode::Bicubic, fallback);
        assert_eq!(nearest.rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_ne!(linear.rgba, nearest.rgba);
        assert!(cubic.rgba.iter().all(|component| component.is_finite()));
        assert!((linear.rgba[3] - 1.0).abs() < 1e-5);
    }
}
