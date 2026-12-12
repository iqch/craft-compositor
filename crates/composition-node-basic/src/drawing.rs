use composition_core::{ramp_color, ramp_stops, conical_position, merge_pixel, MergeOperation, Node, NodeOp, Pixel, CurveMode, CurveSource, RampMode, RasterInfo, ShapeMode, StrokeJoin, StrokeCap};
use composition_node_api::{Channel, ChannelContract, Packet, Raster, RasterFormat, Region, RenderRequest, UpstreamRequests, RASTER_CHANNEL};

mod curve_stack { include!("curve_stack.rs"); }

pub(crate) fn render_polycurve_affine(op:&NodeOp,region:Region,forward:composition_core::Matrix3)->Result<Vec<Pixel>,String> {
    use craft_nurbs::geom::Affine;
    let m=forward;
    if m[2]!=[0.0,0.0,1.0] || !m.iter().flatten().all(|v|v.is_finite()) {return Err("PolyCurve requires a finite affine transform".into());}
    let view=Affine::new([m[0][0] as f64,m[1][0] as f64,m[0][1] as f64,m[1][1] as f64,m[0][2] as f64,m[1][2] as f64]);
    curve_stack::render_stack_view(op,region,None,view)
}
type Point = [f32; 2];
type Bounds = [u32; 4];

fn sub(a: Point, b: Point) -> Point { [a[0] - b[0], a[1] - b[1]] }
fn add(a: Point, b: Point) -> Point { [a[0] + b[0], a[1] + b[1]] }
fn mul(a: Point, f: f32) -> Point { [a[0] * f, a[1] * f] }
fn dot(a: Point, b: Point) -> f32 { a[0] * b[0] + a[1] * b[1] }
fn cross(a: Point, b: Point) -> f32 { a[0] * b[1] - a[1] * b[0] }
fn length(a: Point) -> f32 { dot(a, a).sqrt() }
fn normal(a: Point) -> Point { [-a[1], a[0]] }
fn bounds(a: Point, b: Point) -> [f32; 4] { [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])] }
fn inside(p: Point, b: [f32; 4]) -> bool { p[0] >= b[0] && p[1] >= b[1] && p[0] < b[2] && p[1] < b[3] }
fn float_bounds(b: Bounds) -> [f32; 4] { b.map(|v| v as f32) }
fn clipped(b: [f32; 4], limit: Bounds) -> Option<Bounds> {
    let result = [(b[0].floor().max(limit[0] as f32) as u32).min(limit[2]), (b[1].floor().max(limit[1] as f32) as u32).min(limit[3]), (b[2].ceil().max(0.0) as u32).min(limit[2]), (b[3].ceil().max(0.0) as u32).min(limit[3])];
    (result[0] < result[2] && result[1] < result[3]).then_some(result)
}
fn union(a: Option<Bounds>, b: Option<Bounds>) -> Option<Bounds> {
    match (a, b) { (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]), (a, b) => a.or(b) }
}
/// Bounds of one non-imported PolyCurve block in global canvas coordinates.
/// A native bundle/path may contain pasted curves and Debris outside its root
/// controls, so callers must conservatively use the full allowed extent for it.
fn polycurve_block_bounds(curve: &composition_core::PolyData, fill_enabled: bool, fill: [f32; 4], stroke_enabled: bool, stroke: [f32; 4], stroke_width: f32, join: StrokeJoin, cap: StrokeCap, limit: Bounds) -> Option<Bounds> {
    if curve.native.is_some() { return Some(limit); }
    let has_fill = fill_enabled && curve.closed && curve.vertices.len() > 2 && fill[3] > 0.0;
    let has_stroke = stroke_enabled && stroke_width > 0.0 && (stroke[3] > 0.0 || curve.colored.is_some() && curve.vertices.iter().any(|vertex| vertex.rgba.is_some_and(|rgba| rgba[3] > 0.0)));
    if !has_fill && !has_stroke { return None; }
    let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for vertex in &curve.vertices {
        let p = vertex.point;
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    let native = curve.mode == CurveMode::Nurbs || curve.colored.is_some();
    let join_factor: f32 = if join == StrokeJoin::Miter { 4.0 } else { 1.0 };
    let cap_factor: f32 = if !curve.closed && cap == StrokeCap::Square { std::f32::consts::SQRT_2 } else { 1.0 };
    let factor = join_factor.max(cap_factor);
    let padding = if has_stroke { curve.colored.as_ref().map_or(stroke_width * 0.5 * factor, |colored| colored.offset_amount.abs() as f32 + stroke_width * factor) } else { 0.0 } + if native { 1.0 } else { 0.0 };
    clipped([b[0] - padding, b[1] - padding, b[2] + padding, b[3] + padding], limit)
}

fn polygon_contains(p: Point, vertices: &[Point]) -> bool {
    let mut result = false;
    for (a, b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] { result = !result; }
    }
    result
}
fn segment_stroke(p: Point, a: Point, b: Point, radius: f32) -> bool {
    let d = sub(b, a); let len = length(d);
    if len <= f32::EPSILON { return false; }
    let q = sub(p, a); let t = dot(q, d) / (len * len);
    (0.0..=1.0).contains(&t) && cross(d, q).abs() <= radius * len
}
fn triangle_contains(p: Point, a: Point, b: Point, c: Point) -> bool {
    if cross(sub(b, a), sub(c, a)).abs() <= f32::EPSILON { return false; }
    let values = [cross(sub(b, a), sub(p, a)), cross(sub(c, b), sub(p, b)), cross(sub(a, c), sub(p, c))];
    values.iter().all(|v| *v >= 0.0) || values.iter().all(|v| *v <= 0.0)
}
fn join_contains(p: Point, a: Point, b: Point, c: Point, radius: f32, join: StrokeJoin) -> bool {
    if join == StrokeJoin::Round { return length(sub(p, b)) <= radius; }
    let d = sub(b, a); let e = sub(c, b); let dl = length(d); let el = length(e);
    if dl <= f32::EPSILON || el <= f32::EPSILON { return false; }
    let d = mul(d, 1.0 / dl); let e = mul(e, 1.0 / el); let turn = cross(d, e);
    if turn.abs() <= 1e-5 { return false; }
    let side = -turn.signum();
    let first = add(b, mul(normal(d), side * radius)); let second = add(b, mul(normal(e), side * radius));
    if triangle_contains(p, b, first, second) { return true; }
    if join == StrokeJoin::Bevel { return false; }
    let miter = add(first, mul(d, cross(sub(second, first), e) / turn));
    length(sub(miter, b)) <= radius * 4.0 && triangle_contains(p, first, miter, second)
}
fn endpoint_contains(p: Point, endpoint: Point, neighbor: Option<Point>, radius: f32, cap: StrokeCap) -> bool {
    match cap {
        StrokeCap::Butt => false,
        StrokeCap::Round => length(sub(p, endpoint)) <= radius,
        StrokeCap::Square => neighbor.is_some_and(|neighbor| {
            let outward = sub(endpoint, neighbor);
            let len = length(outward);
            len > f32::EPSILON && segment_stroke(p, endpoint, add(endpoint, mul(outward, radius / len)), radius)
        }),
    }
}
fn stroke_contains(p: Point, vertices: &[Point], closed: bool, radius: f32, join: StrokeJoin, cap: StrokeCap) -> bool {
    if radius <= 0.0 || vertices.len() < 2 { return false; }
    let n = vertices.len();
    let segments = if closed { n } else { n - 1 };
    for i in 0..segments { if segment_stroke(p, vertices[i], vertices[(i + 1) % n], radius) { return true; } }
    if !closed && cap != StrokeCap::Butt {
        let first = vertices[0]; let last = vertices[n - 1];
        let first_neighbor = vertices.iter().copied().skip(1).find(|v| length(sub(*v, first)) > f32::EPSILON);
        let last_neighbor = vertices.iter().copied().rev().skip(1).find(|v| length(sub(*v, last)) > f32::EPSILON);
        if endpoint_contains(p, first, first_neighbor, radius, cap) || endpoint_contains(p, last, last_neighbor, radius, cap) { return true; }
    }
    let start = if closed { 0 } else { 1 }; let end = if closed { n } else { n - 1 };
    (start..end).any(|i| join_contains(p, vertices[(i + n - 1) % n], vertices[i], vertices[(i + 1) % n], radius, join))
}
fn shape_contains(p: Point, b: [f32; 4], mode: ShapeMode) -> bool {
    if !inside(p, b) { return false; }
    if mode == ShapeMode::Box { return true; }
    let rx = (b[2] - b[0]) * 0.5; let ry = (b[3] - b[1]) * 0.5;
    if rx <= 0.0 || ry <= 0.0 { return false; }
    let dx = (p[0] - b[0] - rx) / rx; let dy = (p[1] - b[1] - ry) / ry;
    dx * dx + dy * dy <= 1.0
}

pub(crate) fn curve_data(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::PolyCurve { curve, curve_source, primary_file, stroke, fill_enabled, fill, .. } = &node.op else { return Err("expected PolyCurve".into()); };
    let mut curve = if *curve_source == CurveSource::Input {
        let packet = upstream.input_curve_data(0, request)?;
        if let Some(Channel::NativeCurves(files)) = packet.channel(composition_node_api::NATIVE_CURVES_CHANNEL) {
            let mut result = Packet::new();
            result.insert(composition_node_api::NATIVE_CURVES_CHANNEL, Channel::NativeCurves(std::sync::Arc::clone(files)))?;
            return Ok(result);
        }
        match packet.channel(composition_node_api::CURVE_CHANNEL) {
            Some(Channel::Curve(source)) => source.as_ref().clone(),
            _ => return Err("PolyCurve Input mode requires an upstream curve channel".into()),
        }
    } else { composition_core::polycurve_canvas_proxy(curve, primary_file.as_ref(), *stroke)? };
    curve.fill_rgba = fill_enabled.then_some(*fill);
    let mut packet = Packet::new();
    for (name, spline) in curve.spline_channels() { packet.insert(name, Channel::Spline(std::sync::Arc::new(spline)))?; }
    packet.insert(composition_node_api::CURVE_CHANNEL, Channel::Curve(std::sync::Arc::new(curve)))?;
    Ok(packet)
}

pub fn evaluate(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let options = node.op.generator_options().ok_or("missing generator options")?;
    let description = upstream.input_output_description(0)?;
    let size = description.and_then(|d| d.channels.into_iter().find_map(|channel| match channel.contract { ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions, _ => None })).unwrap_or([options.width, options.height]);
    let request = RenderRequest { canvas: (size[0], size[1]), ..request };
    request.region.validate(request.canvas)?;
    let full = [0, 0, size[0], size[1]];
    let connected = node.inputs.first().copied().flatten().is_some();
    let input = if connected { Some(upstream.input(0, request)?) } else { None };
    let mut resolved_node = node.clone();
    let native_input = if matches!(node.op, NodeOp::PolyCurve { curve_source: CurveSource::Input, .. }) {
        match input.as_ref().and_then(|packet| packet.channel(composition_node_api::NATIVE_CURVES_CHANNEL)) {
            Some(Channel::NativeCurves(files)) => Some(std::sync::Arc::clone(files)),
            Some(_) => return Err("native curve channel has incorrect type".into()),
            None => None,
        }
    } else { None };
    if let NodeOp::PolyCurve { curve, curve_source: CurveSource::Input, primary_file, .. } = &mut resolved_node.op {
        *primary_file = None;
        match input.as_ref().and_then(|packet| packet.channel(composition_node_api::CURVE_CHANNEL)) {
            Some(Channel::Curve(source)) if native_input.is_none() => *curve = source.as_ref().clone(),
            _ if native_input.is_some() => {},
            _ => return Err("PolyCurve Input mode requires an upstream curve or native.curves channel".into()),
        }
    }
    if let NodeOp::PolyCurve { curve, fill_enabled, fill, .. } = &mut resolved_node.op { curve.fill_rgba = fill_enabled.then_some(*fill); }
    // Raster texture belongs to the independent second PolyCurve socket; it never
    // supplies the geometry of socket 0 or changes the Apply/Crop semantics.
    let texture = if matches!(&resolved_node.op, NodeOp::PolyCurve { curve, extra_curves, .. } if curve.colored.is_some() || extra_curves.iter().any(|layer| layer.curve.colored.is_some())) && node.inputs.get(1).copied().flatten().is_some() {
        let source_description = upstream.input_output_description(1)?;
        let texture_size = source_description.as_ref().and_then(|description| description.channels.iter().find_map(|channel| match &channel.contract {
            ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions,
            _ => None,
        })).unwrap_or([request.canvas.0, request.canvas.1]);
        let texture_request = RenderRequest { canvas: (texture_size[0], texture_size[1]), region: Region { x: 0, y: 0, width: texture_size[0], height: texture_size[1] }, ..request };
        let packet = upstream.input(1, texture_request)?;
        Some(packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?.clone())
    } else { None };
    let node = &resolved_node;
    let input_crop = input.as_ref().and_then(|p| p.raster_info()).and_then(|info| info.crop_bounds);
    let limit = if options.use_crop && !matches!(&node.op, NodeOp::PolyCurve { .. }) { input_crop.unwrap_or(full) } else { full };
    let raster = input.as_ref().and_then(|p| p.channel(RASTER_CHANNEL).or_else(|| p.channel("RGBA"))).map(|channel| match channel { Channel::Raster(raster) => Ok(raster), _ => Err("input raster channel has incorrect type") }).transpose()?;
    if matches!(&node.op, NodeOp::PolyCurve { .. }) && raster.is_none() {
        let mut output = input.as_ref().map(|packet| packet.as_ref().clone()).unwrap_or_default();
        let generated = curve_data(node, request, upstream)?;
        for (name, channel) in generated.channels() {
            output.upsert(name.clone(), channel.clone())?;
        }
        return Ok(output);
    }
    let sample_input = |x: u32, y: u32| -> Pixel {
        if !inside([x as f32 + 0.5, y as f32 + 0.5], float_bounds(input_crop.unwrap_or(full))) { return Pixel { rgba: [0.0; 4] }; }
        let Some(r) = raster else { return Pixel { rgba: [0.0; 4] }; };
        if x < r.region.x || y < r.region.y || x - r.region.x >= r.region.width || y - r.region.y >= r.region.height { return Pixel { rgba: [0.0; 4] }; }
        r.pixels[(y - r.region.y) as usize * r.region.width as usize + (x - r.region.x) as usize]
    };
    let shape_bounds = match &node.op { NodeOp::Shape { corner_one, corner_two, .. } => if options.use_crop && input_crop.is_some() { float_bounds(limit) } else { bounds(*corner_one, *corner_two) }, _ => float_bounds(limit) };
    let generated_bounds = match &node.op {
        NodeOp::Shape { .. } => clipped(shape_bounds, limit),
        NodeOp::Ramp { .. } => Some(limit),
        NodeOp::PolyCurve { curve, extra_curves, primary_enabled, primary_file, fill_enabled, fill, stroke_enabled, stroke, stroke_width, join, cap, .. } => {
            let mut extent = if !*primary_enabled { None } else if primary_file.is_some() || native_input.is_some() { Some(limit) } else {
                polycurve_block_bounds(curve, *fill_enabled, *fill, *stroke_enabled, *stroke, *stroke_width, *join, *cap, limit)
            };
            for block in extra_curves.iter().filter(|block| block.enabled) {
                let block_extent = if block.file.is_some() { Some(limit) } else {
                    polycurve_block_bounds(&block.curve, block.fill_enabled, block.fill, block.stroke_enabled, block.stroke, block.stroke_width, block.join, block.cap, limit)
                };
                extent = union(extent, block_extent);
            }
            extent
        },
        _ => None,
    };
    let polygon_points: Vec<Point> = Vec::new();
    let mut native_pixels = None;
    if matches!(&node.op, NodeOp::PolyCurve { .. }) {
        if let Some(b) = generated_bounds {
            let left = b[0].max(request.region.x);
            let top = b[1].max(request.region.y);
            let right = b[2].min(request.region.x + request.region.width);
            let bottom = b[3].min(request.region.y + request.region.height);
            if left < right && top < bottom {
                let region = Region { x: left, y: top, width: right - left, height: bottom - top };
                native_pixels = Some((region, match &native_input {
                    Some(files) => curve_stack::render_native_bundles(files, region)?,
                    None => curve_stack::render_stack(&node.op, region, texture.as_ref())?,
                }));
            }
        }
    }
    let stops = if let NodeOp::Ramp { gradient, mode, .. } = &node.op { ramp_stops(gradient, *mode) } else { Vec::new() };
    let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("generator ROI too large")?;
    let mut pixels = Vec::with_capacity(count);
    for y in request.region.y..request.region.y + request.region.height {
        for x in request.region.x..request.region.x + request.region.width {
            let background = sample_input(x, y);
            if !generated_bounds.is_some_and(|[left, top, right, bottom]| x >= left && y >= top && x < right && y < bottom) {
                pixels.push(if options.apply && raster.is_some() { background } else { Pixel { rgba: [0.0; 4] } });
                continue;
            }
            if let Some((region, native)) = &native_pixels {
                let generated = native[(y - region.y) as usize * region.width as usize + (x - region.x) as usize];
                pixels.push(if options.apply && raster.is_some() { merge_pixel(generated, background, options.operation, 1.0) } else { generated });
                continue;
            }
            let mut value = [0.0; 4];
            for dy in [0.25, 0.75] { for dx in [0.25, 0.75] {
                let point = [x as f32 + dx, y as f32 + dy];
                if !inside(point, float_bounds(limit)) { continue; }
                let pixel = match &node.op {
                    NodeOp::Shape { mode, rgba, .. } => if shape_contains(point, shape_bounds, *mode) { Pixel::from_straight(*rgba) } else { Pixel { rgba: [0.0; 4] } },
                    NodeOp::Ramp { mode, gradient, .. } => {
                        let axis = sub(gradient.end.point, gradient.start.point); let delta = sub(point, gradient.start.point); let len = length(axis).max(f32::EPSILON);
                        let t = match mode { RampMode::Linear => dot(delta, axis)/(len*len), RampMode::Radial => length(delta)/len, RampMode::Conical => conical_position(gradient, point), RampMode::Heightmap => { let c = background.straight(); 0.2126*c[0] + 0.7152*c[1] + 0.0722*c[2] } };
                        Pixel::from_straight(ramp_color(&stops, *mode, t))
                    }
                    NodeOp::PolyCurve { curve, fill, stroke, stroke_width, join, cap, fill_enabled, stroke_enabled, .. } => {
                        let base = if *fill_enabled && curve.closed && polygon_contains(point, &polygon_points) { Pixel::from_straight(*fill) } else { Pixel { rgba: [0.0; 4] } };
                        if *stroke_enabled && stroke_contains(point, &polygon_points, curve.closed, *stroke_width * 0.5, *join, *cap) { merge_pixel(Pixel::from_straight(*stroke), base, MergeOperation::Over, 1.0) } else { base }
                    }
                    _ => unreachable!(),
                };
                for (i, c) in value.iter_mut().enumerate() { *c += pixel.rgba[i] * 0.25; }
            } }
            let generated = Pixel { rgba: value };
            pixels.push(if options.apply && raster.is_some() { merge_pixel(generated, background, options.operation, 1.0) } else { generated });
        }
    }
    let mut packet = Packet::new();
    if let Some(input) = &input {
        for (name, channel) in input.channels() {
            if matches!(name.as_str(), RASTER_CHANNEL | "RGBA" | composition_node_api::RASTER_INFO_CHANNEL | composition_node_api::DIRTY_CHANNEL) { continue; }
            if ((name == composition_node_api::CURVE_CHANNEL || matches!(name.as_str(), "spline.width" | "spline.offset" | "spline.opacity")) && matches!(node.op, NodeOp::PolyCurve { .. })) || (name == composition_node_api::RAMP_CHANNEL && matches!(node.op, NodeOp::Ramp { .. })) { continue; }
            packet.insert(name.clone(), channel.clone())?;
            if let Some(origin) = input.channel_origin(name) { packet.set_channel_origin(name, origin.clone())?; }
            if let Some(modified) = input.channel_last_modified(name) { packet.set_channel_last_modified(name, modified.clone())?; }
        }
    }
    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
    let mut info = RasterInfo::new(RasterFormat::rgba32f(Some(size)), size)?;
    info.ndc_bounds = input.as_ref().and_then(|p| p.raster_info()).and_then(|i| i.ndc_bounds);
    let crop = if options.apply && raster.is_some() { union(Some(input_crop.unwrap_or(full)), generated_bounds) } else { generated_bounds };
    info.crop_bounds = crop.filter(|bounds| *bounds != full);
    packet.set_raster_info(info)?;
    match &node.op {
        NodeOp::PolyCurve { curve, primary_file, stroke, .. } => {
            if let Some(files) = native_input {
                if packet.channel(composition_node_api::NATIVE_CURVES_CHANNEL).is_none() {
                    packet.insert(composition_node_api::NATIVE_CURVES_CHANNEL, Channel::NativeCurves(files))?;
                }
                for (name, spline) in curve.spline_channels() { packet.insert(name, Channel::Spline(std::sync::Arc::new(spline)))?; }
            } else {
                let output_curve = composition_core::polycurve_canvas_proxy(curve, primary_file.as_ref(), *stroke)?;
                for (name, spline) in output_curve.spline_channels() { packet.insert(name, Channel::Spline(std::sync::Arc::new(spline)))?; }
                packet.insert(composition_node_api::CURVE_CHANNEL, Channel::Curve(std::sync::Arc::new(output_curve)))?;
            }
        }
        NodeOp::Ramp { mode, gradient, .. } => packet.insert(composition_node_api::RAMP_CHANNEL, Channel::Ramp(std::sync::Arc::new(composition_core::RampOutput { mode: *mode, gradient: gradient.clone() })))?,
        _ => {}
    }
    Ok(packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shape_circle_and_box_use_normalized_bounds() {
        let b = bounds([8.0, 2.0], [2.0, 8.0]);
        assert_eq!(b, [2.0, 2.0, 8.0, 8.0]);
        assert!(shape_contains([2.1, 2.1], b, ShapeMode::Box));
        assert!(!shape_contains([2.1, 2.1], b, ShapeMode::Circle));
        assert!(shape_contains([5.0, 5.0], b, ShapeMode::Circle));
    }
    #[test]
    fn open_polyline_has_no_closing_stroke() {
        let points = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]];
        assert!(!stroke_contains([2.0, 2.0], &points, false, 0.2, StrokeJoin::Round, StrokeCap::Butt));
        assert!(stroke_contains([2.0, 2.0], &points, true, 0.2, StrokeJoin::Round, StrokeCap::Butt));
    }
    #[test]
    fn polygon_caps_are_independent_of_join_and_ignored_on_closed_paths() {
        let points = [[10.0, 10.0], [30.0, 10.0]];
        for join in [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel] {
            for cap in [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square] {
                assert_eq!(stroke_contains([6.5, 10.0], &points, false, 4.0, join, cap), cap != StrokeCap::Butt);
                assert_eq!(stroke_contains([6.5, 6.5], &points, false, 4.0, join, cap), cap == StrokeCap::Square);
                assert_eq!(stroke_contains([33.5, 10.0], &points, false, 4.0, join, cap), cap != StrokeCap::Butt);
            }
        }
        let closed = [[10.0, 10.0], [30.0, 10.0], [20.0, 30.0]];
        for y in 5..35 { for x in 5..35 {
            let p = [x as f32 + 0.5, y as f32 + 0.5];
            assert_eq!(stroke_contains(p, &closed, true, 4.0, StrokeJoin::Bevel, StrokeCap::Butt), stroke_contains(p, &closed, true, 4.0, StrokeJoin::Bevel, StrokeCap::Square));
        } }
    }
    #[test]
    fn polycurve_square_caps_keep_tight_crop_even_with_thick_stroke() {
        let mut curve = composition_core::PolyData::polygon([[32.0, 32.0], [64.0, 64.0]], false);
        let limit = [0, 0, 96, 96];
        let bounds = polycurve_block_bounds(&curve, false, [0.0; 4], true, [1.0; 4], 20.0, StrokeJoin::Bevel, StrokeCap::Square, limit).unwrap();
        assert!(bounds[0] <= 17 && bounds[1] <= 17 && bounds[2] >= 79 && bounds[3] >= 79);
        assert_ne!(bounds, limit);
        curve.mode = CurveMode::Nurbs;
        let native_bounds = polycurve_block_bounds(&curve, false, [0.0; 4], true, [1.0; 4], 20.0, StrokeJoin::Bevel, StrokeCap::Square, limit).unwrap();
        assert_ne!(native_bounds, limit);
    }
    #[test]
    fn polycurve_fill_without_stroke_uses_single_native_coverage_pixel() {
        let mut curve = composition_core::PolyData::polygon([[8.0, 8.0], [32.0, 8.0], [32.0, 32.0], [8.0, 32.0]], true);
        curve.mode = CurveMode::Nurbs;
        assert_eq!(polycurve_block_bounds(&curve, true, [1.0; 4], true, [1.0; 4], 0.0, StrokeJoin::Round, StrokeCap::Butt, [0, 0, 40, 40]), Some([7, 7, 33, 33]));
    }
    #[test]
    fn polycurve_ignores_hidden_blocks_and_unions_visible_bounds() {
        let mut op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { primary_enabled, extra_curves, .. } = &mut op else { unreachable!() };
        *primary_enabled = false;
        let mut visible = composition_core::PolyCurveLayer::default();
        visible.curve = composition_core::PolyData::polygon([[20.0, 20.0], [40.0, 20.0]], false);
        visible.stroke_width = 2.0;
        let mut hidden = visible.clone();
        hidden.curve = composition_core::PolyData::polygon([[70.0, 70.0], [85.0, 70.0]], false);
        hidden.enabled = false;
        extra_curves.extend([visible, hidden]);
        let NodeOp::PolyCurve { curve, primary_enabled, extra_curves, primary_file, fill_enabled, fill, stroke_enabled, stroke, stroke_width, join, cap, .. } = &op else { unreachable!() };
        let limit = [0, 0, 96, 96];
        let mut extent = if !*primary_enabled { None } else if primary_file.is_some() { Some(limit) } else { polycurve_block_bounds(curve, *fill_enabled, *fill, *stroke_enabled, *stroke, *stroke_width, *join, *cap, limit) };
        for block in extra_curves.iter().filter(|block| block.enabled) {
            extent = union(extent, polycurve_block_bounds(&block.curve, block.fill_enabled, block.fill, block.stroke_enabled, block.stroke, block.stroke_width, block.join, block.cap, limit));
        }
        assert_eq!(extent, Some([19, 19, 41, 21]));
    }
    struct PassthroughInput(Packet);

    impl UpstreamRequests for PassthroughInput {
        fn input(&self, _: usize, _: RenderRequest) -> Result<std::sync::Arc<Packet>, String> { Ok(std::sync::Arc::new(self.0.clone())) }
        fn external(&self, _: composition_core::NodeId, _: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _: usize) -> Result<Option<composition_node_api::OutputDescription>, String> { Ok(None) }
    }

    #[test]
    fn polycurve_without_raster_passes_data_without_allocating_raster() {
        let mut graph = composition_core::Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Source").unwrap();
        let curve = graph.add(NodeOp::poly_curve_default(), "PolyCurve").unwrap();
        graph.connect(source, curve, 0).unwrap();
        let mut packet = Packet::new();
        packet.insert("hand", Channel::Point([1.0, 2.0])).unwrap();
        let request = RenderRequest { frame: 2, canvas: (32, 32), region: Region { x: 0, y: 0, width: 32, height: 32 } };
        let result = evaluate(graph.node(curve).unwrap(), request, &PassthroughInput(packet)).unwrap();
        assert_eq!(result.point("hand"), Some([1.0, 2.0]));
        assert!(result.channel(composition_node_api::CURVE_CHANNEL).is_some());
        assert!(result.channel(RASTER_CHANNEL).is_none());
    }

    #[test]
    fn crop_union_enlarges_for_shape_outside_input_crop() {
        assert_eq!(union(Some([2, 2, 4, 4]), Some([5, 1, 9, 6])), Some([2, 1, 9, 6]));
    }
}
