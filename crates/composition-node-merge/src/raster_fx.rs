use composition_core::{AlphaMode, AlphaMultiplyMode, MergeOperation, Node, NodeOp, Pixel, Profile, RasterFormat, RasterInfo, StrokeCap, SymmetryMode, merge_pixel};
use composition_node_api::{raster_output, Channel, NodeKernel, OutputDescription, Packet, Raster, Region, RenderRequest, UpstreamRequests, RASTER_CHANNEL};
use super::{input_format, requested_part, sample};

pub struct RasterFxKernel;

fn bilinear(raster: &Raster, point: [f32; 2], crop: Option<[u32; 4]>) -> Pixel {
    if point.iter().any(|v| !v.is_finite()) { return Pixel { rgba: [0.0; 4] }; }
    let x0 = point[0].floor();
    let y0 = point[1].floor();
    if x0 < -1.0 || y0 < -1.0 || x0 >= u32::MAX as f32 || y0 >= u32::MAX as f32 { return Pixel { rgba: [0.0; 4] }; }
    let fx = point[0] - x0;
    let fy = point[1] - y0;
    let get = |x: f32, y: f32| if x < 0.0 || y < 0.0 { Pixel { rgba: [0.0; 4] } } else { sample(Some(raster), x as u32, y as u32, crop) };
    let a = get(x0, y0).rgba;
    let b = get(x0 + 1.0, y0).rgba;
    let c = get(x0, y0 + 1.0).rgba;
    let d = get(x0 + 1.0, y0 + 1.0).rgba;
    let mut rgba = [0.0; 4];
    for channel in 0..4 { rgba[channel] = (a[channel] * (1.0 - fx) + b[channel] * fx) * (1.0 - fy) + (c[channel] * (1.0 - fx) + d[channel] * fx) * fy; }
    Pixel { rgba }
}

fn shuffle_pixel(pixel: Pixel, shuffle: &str) -> Pixel {
    let source = pixel.straight();
    let symbols = shuffle.as_bytes();
    let mut out = [0.0; 4];
    for i in 0..4 {
        let symbol = if symbols.len() == 1 { if i == 3 { b'1' } else { symbols[0] } }
            else if i < symbols.len() { symbols[i] } else if i == 3 { b'1' } else { b'0' };
        out[i] = match symbol { b'R' => source[0], b'G' => source[1], b'B' => source[2], b'A' => source[3], b'1' => 1.0, _ => 0.0 };
    }
    Pixel::from_straight(out)
}

fn alpha_pixel(pixel: Pixel, mode: AlphaMultiplyMode) -> Pixel {
    let mut rgba = pixel.rgba;
    if matches!(mode, AlphaMultiplyMode::Premultiply) {
        let alpha = rgba[3];
        for channel in &mut rgba[..3] { *channel *= alpha; }
    } else if rgba[3].abs() > 1e-8 {
        let inverse = 1.0 / rgba[3];
        for channel in &mut rgba[..3] { *channel *= inverse; }
    } else { rgba[..3].fill(0.0); }
    Pixel { rgba }
}

#[cfg(test)]
fn solve_homography(dst: [[f32; 2]; 4]) -> Option<[f64; 8]> {
    let src = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut rows = [[0.0_f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = (dst[i][0] as f64, dst[i][1] as f64);
        let (u, v) = (src[i][0], src[i][1]);
        rows[2*i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u*x, -u*y, u];
        rows[2*i+1] = [0.0, 0.0, 0.0, x, y, 1.0, -v*x, -v*y, v];
    }
    for i in 0..8 {
        let pivot = (i..8).max_by(|a, b| rows[*a][i].abs().total_cmp(&rows[*b][i].abs()))?;
        if rows[pivot][i].abs() < 1e-12 { return None; }
        rows.swap(i, pivot);
        let scale = rows[i][i];
        for j in i..9 { rows[i][j] /= scale; }
        for k in 0..8 {
            if k == i { continue; }
            let factor = rows[k][i];
            for j in i..9 { rows[k][j] -= factor * rows[i][j]; }
        }
    }
    Some(std::array::from_fn(|i| rows[i][8]))
}

#[cfg(test)]
fn mapped_homography(h: [f64; 8], uv: [f32; 2], dimensions: [u32; 2]) -> Option<[f32; 2]> {
    let (x, y) = (uv[0] as f64, uv[1] as f64);
    let denominator = h[6]*x + h[7]*y + 1.0;
    if denominator.abs() < 1e-12 { return None; }
    let u = (h[0]*x + h[1]*y + h[2]) / denominator;
    let v = (h[3]*x + h[4]*y + h[5]) / denominator;
    if !u.is_finite() || !v.is_finite() { return None; }
    Some([(u as f32)*dimensions[0] as f32-0.5, (v as f32)*dimensions[1] as f32-0.5])
}

fn resolved_point(packet: &Packet, name: &str, fallback: [f32; 2], scale: [f32; 2], limit: f32) -> [f32; 2] {
    if name.is_empty() { return fallback; }
    packet.point(name).map(|value| [value[0] * scale[0], value[1] * scale[1]])
        .filter(|value| value.iter().all(|coord| coord.is_finite() && coord.abs() <= limit)).unwrap_or(fallback)
}

fn symmetry_point(position: [f32; 2], dimensions: [u32; 2], center: [f32; 2], axis: [f32; 2], mode: SymmetryMode, sides: u32, sway: bool, source_left: bool) -> [f32; 2] {
    let cx = center[0]*dimensions[0] as f32;
    let cy = center[1]*dimensions[1] as f32;
    let vx = (axis[0]-center[0])*dimensions[0] as f32;
    let vy = (axis[1]-center[1])*dimensions[1] as f32;
    let length = (vx*vx + vy*vy).sqrt().max(1e-8);
    let direction = [vx/length, vy/length];
    let r = [position[0]-cx, position[1]-cy];
    if mode == SymmetryMode::Mirror {
        let cross = direction[0]*r[1]-direction[1]*r[0];
        if (cross <= 0.0) == source_left { return position; }
        let projection = direction[0]*r[0] + direction[1]*r[1];
        return [cx + 2.0*projection*direction[0] - r[0], cy + 2.0*projection*direction[1] - r[1]];
    }
    let sign = if source_left { -1.0 } else { 1.0 };
    let full = std::f32::consts::TAU;
    let wedge = full/sides as f32;
    let relative = sign*(r[1].atan2(r[0]) - direction[1].atan2(direction[0]));
    let theta = relative.rem_euclid(full);
    let index = (theta/wedge).floor() as u32;
    let local = theta - index as f32*wedge;
    let folded = if sway && sides % 2 == 0 && index % 2 == 1 { wedge-local } else { local };
    let mapped = direction[1].atan2(direction[0]) + sign*folded;
    let radius = (r[0]*r[0]+r[1]*r[1]).sqrt();
    [cx + radius*mapped.cos(), cy + radius*mapped.sin()]
}

fn profile_value(profile: &Profile, x: f64) -> f32 {
    if profile.points.is_empty() { return 1.0; }
    // Use the same monotonic spline evaluation shown by ComposeCraft's PolyCurve control.
    profile.at(x.clamp(0.0, 1.0)).clamp(0.0, 1.0) as f32
}

fn line_coverage(axial: f32, transverse: f32, length: f32, segments: [bool; 3], width: f32, cap: StrokeCap) -> f32 {
    let half = width * 0.5;
    let bounds = [f32::NEG_INFINITY, 0.0, length, f32::INFINITY];
    let mut coverage: f32 = 0.0;
    let mut index = 0;
    while index < segments.len() {
        if !segments[index] { index += 1; continue; }
        let start = bounds[index];
        while index + 1 < segments.len() && segments[index + 1] { index += 1; }
        let end = bounds[index + 1];
        // Adjacent enabled sections form one continuous stroke, without internal caps.
        let nearest = axial.clamp(start, end);
        let axial_edge = (start - axial).max(axial - end);
        let distance = match cap {
            StrokeCap::Butt => (transverse.abs() - half).max(axial_edge),
            StrokeCap::Square => (transverse.abs() - half).max(axial_edge - half),
            StrokeCap::Round => ((axial - nearest).powi(2) + transverse.powi(2)).sqrt() - half,
        };
        coverage = coverage.max((0.5 - distance).clamp(0.0, 1.0));
        index += 1;
    }
    coverage
}

fn line_pixel(base: Pixel, p: [f32; 2], first: [f32; 2], second: [f32; 2], segments: [bool; 3], width: f32, color: [f32; 4], operation: MergeOperation, opacity: &Profile, cap: StrokeCap) -> Pixel {
    let vector = [second[0]-first[0], second[1]-first[1]];
    let norm = vector[0]*vector[0]+vector[1]*vector[1];
    if norm < 1e-8 { return base; }
    let length = norm.sqrt();
    let diff = [p[0]-first[0], p[1]-first[1]];
    let axial = (diff[0]*vector[0]+diff[1]*vector[1])/length;
    let distance_signed = (vector[0]*diff[1]-vector[1]*diff[0])/length;
    let coverage = line_coverage(axial, distance_signed, length, segments, width, cap);
    let transverse = ((distance_signed/width)+0.5).clamp(0.0,1.0);
    let a = color[3]*coverage*profile_value(opacity, transverse as f64);
    if a <= 0.0 { return base; }
    let foreground = Pixel::from_straight([color[0], color[1], color[2], a]);
    merge_pixel(foreground, base, operation, 1.0)
}

impl NodeKernel for RasterFxKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        let mut format = RasterFormat::rgba32f(None);
        match &node.op {
            NodeOp::AlphaMult { mode: AlphaMultiplyMode::Unpremultiply } => format.alpha_mode = AlphaMode::Straight,
            NodeOp::ChannelShuffle { shuffle } if shuffle.len() == 1 => { format.components = vec![shuffle.clone()]; format.alpha_mode = AlphaMode::None; },
            _ => {},
        }
        node.outputs.iter().map(|output| raster_output(&output.name, format.clone())).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        if output != 0 { return Err(format!("Raster FX node {} has no output {output}", node.id)); }
        let format = input_format(upstream, 0)?.ok_or_else(|| format!("Raster FX node {} requires a raster source", node.id))?;
        let dimensions = format.dimensions.unwrap_or([request.canvas.0, request.canvas.1]);
        request.region.validate((dimensions[0], dimensions[1]))?;
        if let NodeOp::FourPoints { corners, corner_names } = &node.op {
            let source = upstream.input(0, request)?;
            let mapped = std::array::from_fn(|i| {
                let name = &corner_names[i];
                if name.is_empty() { return corners[i]; }
                source.point(name).and_then(|point| composition_core::matrix_point(source.channel_transform(name)?, point))
                    .map(|p| [p[0]/dimensions[0] as f32,p[1]/dimensions[1] as f32])
                    .filter(|p| p.iter().all(|v| v.is_finite() && v.abs()<=64.0)).unwrap_or(corners[i])
            });
            let matrix = composition_core::four_points_matrix(mapped, dimensions).ok_or("4Points requires a non-degenerate quadrilateral")?;
            let mut result = (*source).clone();
            let name = if source.channel(RASTER_CHANNEL).is_some() { RASTER_CHANNEL } else { "RGBA" };
            result.append_channel_transform(name,matrix)?;
            return Ok(result);
        }
        let needs_full = matches!(node.op, NodeOp::Symmetry { .. });
        let region = if needs_full { Region { x: 0, y: 0, width: dimensions[0], height: dimensions[1] } }
            else if let NodeOp::Flip { horizontal, vertical } = &node.op {
                Region {
                    x: if *horizontal { dimensions[0] - (request.region.x + request.region.width) } else { request.region.x },
                    y: if *vertical { dimensions[1] - (request.region.y + request.region.height) } else { request.region.y },
                    width: request.region.width, height: request.region.height,
                }
            } else { requested_part(request, dimensions).ok_or("Raster FX request has no overlap")? };
        let upstream_request = RenderRequest { region, canvas: (dimensions[0], dimensions[1]), frame: request.frame };
        let source = upstream.input(0, upstream_request)?;
        let raster = source.channel(RASTER_CHANNEL).or_else(|| source.channel("RGBA")).and_then(|v| if let Channel::Raster(r) = v { Some(r) } else { None }).ok_or("Raster FX input has no raster channel")?;
        let info = source.raster_info();
        let crop = info.and_then(|i| i.crop_bounds);
        let symmetry_points = if let NodeOp::Symmetry { center, center_name, axis, axis_name, .. } = &node.op {
            Some((resolved_point(&source, center_name, *center, [1.0 / dimensions[0] as f32, 1.0 / dimensions[1] as f32], 64.0), resolved_point(&source, axis_name, *axis, [1.0 / dimensions[0] as f32, 1.0 / dimensions[1] as f32], 64.0)))
        } else { None };
        let line_points = if let NodeOp::Line { first, first_name, second, second_name, .. } = &node.op {
            Some((resolved_point(&source, first_name, *first, [1.0, 1.0], 1e7), resolved_point(&source, second_name, *second, [1.0, 1.0], 1e7)))
        } else { None };
        let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Raster FX ROI exceeds address space")?;
        let mut pixels = Vec::with_capacity(count);
        for y in request.region.y..request.region.y+request.region.height {
            for x in request.region.x..request.region.x+request.region.width {
                let at = [x as f32+0.5, y as f32+0.5];
                let transformed = match &node.op {
                    NodeOp::Flip { horizontal, vertical } => {
                        let sx = if *horizontal { dimensions[0]-1-x } else { x };
                        let sy = if *vertical { dimensions[1]-1-y } else { y };
                        sample(Some(raster), sx, sy, crop)
                    }
                    NodeOp::Symmetry { mode, sides, sway, source_left, .. } => {
                        let (center, axis) = symmetry_points.expect("resolved Symmetry points");
                        let pt = symmetry_point(at, dimensions, center, axis, *mode, *sides, *sway, *source_left);
                        bilinear(raster, [pt[0]-0.5, pt[1]-0.5], crop)
                    }
                    NodeOp::ChannelShuffle { shuffle } => shuffle_pixel(sample(Some(raster), x, y, crop), shuffle),
                    NodeOp::AlphaMult { mode } => alpha_pixel(sample(Some(raster), x, y, crop), *mode),
                    NodeOp::Line { segments, width, rgba, operation, cap, opacity, .. } => {
                        let (first, second) = line_points.expect("resolved Line points");
                        line_pixel(sample(Some(raster), x, y, crop), at, first, second, *segments, *width, *rgba, *operation, opacity, *cap)
                    },
                    _ => return Err("unrecognized Raster FX operation".into()),
                };
                pixels.push(transformed);
            }
        }
        let mut result = Packet::new();
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        let mut output_format = format;
        if let NodeOp::ChannelShuffle { shuffle } = &node.op {
            if shuffle.len() == 1 { output_format.components = vec![shuffle.clone()]; output_format.alpha_mode = AlphaMode::None; }
        }
        if let NodeOp::AlphaMult { mode } = &node.op {
            output_format.alpha_mode = if *mode == AlphaMultiplyMode::Unpremultiply { AlphaMode::Straight } else { AlphaMode::Premultiplied };
        }
        let mut output_info = RasterInfo::new(output_format, dimensions)?;
        output_info.ndc_bounds = info.and_then(|i| i.ndc_bounds);
        output_info.crop_bounds = if needs_full || matches!(node.op, NodeOp::Line { .. } | NodeOp::ChannelShuffle { .. }) { None } else { crop };
        result.set_raster_info(output_info)?;
        result.inherit_spatial(&source)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FlipSource;

    impl UpstreamRequests for FlipSource {
        fn input(&self, slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            assert_eq!(slot, 0);
            assert_eq!(request.region, Region { x: 3, y: 0, width: 1, height: 1 });
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel::from_straight([0.2,0.4,0.6,1.0])])?))?;
            packet.set_raster_info(RasterInfo::new(RasterFormat::rgba32f(Some([4,1])),[4,1])?)?;
            Ok(std::sync::Arc::new(packet))
        }

        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }

        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> {
            Ok(Some(raster_output("RGBA",RasterFormat::rgba32f(Some([4,1])))))
        }
    }

    #[test]
    fn flip_requests_only_reflected_roi() {
        let mut graph = composition_core::Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Source").unwrap();
        let effect = graph.add(NodeOp::Flip { horizontal: true, vertical: false }, "Flip").unwrap();
        graph.connect(source,effect,0).unwrap();
        let request=RenderRequest { region: Region { x:0,y:0,width:1,height:1 }, canvas:(4,1),frame:1 };
        let packet = RasterFxKernel.evaluate(graph.node(effect).unwrap(),0,request,&FlipSource).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba,[0.2,0.4,0.6,1.0]);
    }

    #[test]
    fn shuffle_examples() {
        let pixel = Pixel::from_straight([0.2, 0.4, 0.6, 0.5]);
        assert_eq!(shuffle_pixel(pixel, "AAA1").rgba, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(shuffle_pixel(pixel, "A").rgba, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(shuffle_pixel(pixel, "R00A").rgba, [0.1, 0.0, 0.0, 0.5]);
        assert_eq!(shuffle_pixel(pixel, "G001").rgba, [0.4, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn alpha_roundtrip() {
        let original = Pixel { rgba: [0.6, 0.4, 0.2, 0.5] };
        let premult = alpha_pixel(original, AlphaMultiplyMode::Premultiply);
        assert_eq!(premult.rgba, [0.3, 0.2, 0.1, 0.5]);
        let restored = alpha_pixel(premult, AlphaMultiplyMode::Unpremultiply);
        for i in 0..4 { assert!((restored.rgba[i]-original.rgba[i]).abs() < 1e-6); }
    }

    #[test]
    fn four_points_identity_and_singularity() {
        let identity = [[0.0, 0.0],[1.0, 0.0],[1.0,1.0],[0.0,1.0]];
        let h = solve_homography(identity).unwrap();
        let p = mapped_homography(h, [0.25, 0.75], [100, 100]).unwrap();
        assert!((p[0]-24.5).abs() < 1e-3 && (p[1]-74.5).abs() < 1e-3);
        assert!(solve_homography([[0.0, 0.0];4]).is_none());
    }

    #[test]
    fn line_segment_and_profile() {
        let blank = Pixel { rgba: [0.0; 4] };
        let profile = Profile { points: vec![[0.0,1.0],[1.0,1.0]] };
        let at = line_pixel(blank,[5.0,0.0],[0.0,0.0],[10.0,0.0],[false,true,false],2.0,[1.0;4],MergeOperation::Over,&profile, StrokeCap::Butt);
        assert_eq!(at.rgba, [1.0;4]);
        let beyond = line_pixel(blank,[15.0,0.0],[0.0,0.0],[10.0,0.0],[false,true,false],2.0,[1.0;4],MergeOperation::Over,&profile, StrokeCap::Butt);
        assert_eq!(beyond.rgba, [0.0;4]);
    }

    #[test]
    fn line_caps_apply_only_at_exposed_section_ends() {
        let half = 3.0;
        // At an open start: square includes its corner, round does not, butt clips it.
        let (axis, transverse) = (-2.5, 2.5);
        assert_eq!(line_coverage(axis, transverse, 10.0, [false, true, false], half * 2.0, StrokeCap::Butt), 0.0);
        assert_eq!(line_coverage(axis, transverse, 10.0, [false, true, false], half * 2.0, StrokeCap::Round), 0.0);
        assert_eq!(line_coverage(axis, transverse, 10.0, [false, true, false], half * 2.0, StrokeCap::Square), 1.0);
        assert_eq!(line_coverage(-2.0, 0.0, 10.0, [false, true, false], half * 2.0, StrokeCap::Round), 1.0);
        // No cap or seam where both adjacent sections are enabled.
        assert_eq!(line_coverage(0.0, 0.0, 10.0, [true, true, false], half * 2.0, StrokeCap::Butt), 1.0);
        // A selected ray has an end only at the nearest control point.
        assert_eq!(line_coverage(-4.0, 0.0, 10.0, [true, false, false], half * 2.0, StrokeCap::Round), 1.0);
        assert_eq!(line_coverage(2.0, 0.0, 10.0, [true, false, false], half * 2.0, StrokeCap::Round), 1.0);
        assert_eq!(line_coverage(4.0, 0.0, 10.0, [true, false, false], half * 2.0, StrokeCap::Round), 0.0);
    }

    #[test]
    fn line_opacity_uses_the_same_profile_spline_as_the_editor() {
        let curve = Profile { points: vec![[0.0, 0.0], [0.3, 0.9], [1.0, 0.1]] };
        for t in [0.0, 0.1, 0.29, 0.5, 0.9, 1.0] {
            assert!((profile_value(&curve, t) as f64 - curve.at(t)).abs() < 1e-6);
        }
    }

    #[test]
    fn named_spatial_channels_override_fallback_and_survive_raster_fx() {
        let mut packet = Packet::new();
        packet.insert("tracked.start", Channel::Point([1.0, 1.0])).unwrap();
        packet.insert("tracked.end", Channel::Point([3.0, 1.0])).unwrap();
        packet.insert("matrix", Channel::Matrix([[1.0, 0.0, 3.0], [0.0, 1.0, 4.0], [0.0, 0.0, 1.0]])).unwrap();
        assert_eq!(resolved_point(&packet, "tracked.start", [9.0, 9.0], [1.0, 1.0], 1e7), [1.0, 1.0]);
        assert_eq!(resolved_point(&packet, "missing", [9.0, 9.0], [1.0, 1.0], 1e7), [9.0, 9.0]);
        let mut result = Packet::new();
        result.inherit_spatial(&packet).unwrap();
        assert_eq!(result.point("tracked.end"), Some([3.0, 1.0]));
        assert!(result.matrix("matrix").is_some());
        let white = [1.0; 4];
        let result = line_pixel(Pixel { rgba: [0.0; 4] }, [2.0, 1.0], resolved_point(&packet, "tracked.start", [100.0, 100.0], [1.0, 1.0], 1e7), resolved_point(&packet, "tracked.end", [200.0, 100.0], [1.0, 1.0], 1e7), [false, true, false], 2.0, white, MergeOperation::Over, &Profile { points: vec![[0.0, 1.0], [1.0, 1.0]] }, StrokeCap::Butt);
        assert_eq!(result.rgba, [1.0; 4]);
    }

    struct NamedRasterSource;
    impl UpstreamRequests for NamedRasterSource {
        fn input(&self, _slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            let mut packet = Packet::new();
            let count = request.region.width as usize * request.region.height as usize;
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![Pixel { rgba: [0.0; 4] }; count])?))?;
            packet.set_raster_info(RasterInfo::new(RasterFormat::rgba32f(Some([4, 4])), [4, 4])?)?;
            packet.insert("track.start", Channel::Point([1.0, 1.0]))?;
            packet.insert("track.end", Channel::Point([3.0, 1.0]))?;
            packet.insert("track.transform", Channel::Matrix([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]))?;
            Ok(std::sync::Arc::new(packet))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(Some(raster_output("raster", RasterFormat::rgba32f(Some([4, 4]))))) }
    }

    #[test]
    fn line_renders_using_incoming_named_point_channels() {
        let mut graph = composition_core::Graph::new();
        let mut operation = NodeOp::line_default();
        if let NodeOp::Line { first, second, first_name, second_name, .. } = &mut operation {
            *first = [100.0, 100.0];
            *second = [200.0, 100.0];
            *first_name = "track.start".into();
            *second_name = "track.end".into();
        }
        let id = graph.add(operation, "Line").unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 4, height: 4 }, frame: 1, canvas: (4, 4) };
        let output = RasterFxKernel.evaluate(graph.node(id).unwrap(), 0, request, &NamedRasterSource).unwrap();
        let raster = output.raster(RASTER_CHANNEL).unwrap();
        assert!(raster.pixels[1 * 4 + 2].rgba[3] > 0.99);
        assert!(output.point("track.start").is_some());
        assert!(output.matrix("track.transform").is_some());
    }

    #[test]
    fn symmetry_mirror_side() {
        let dimensions = [100, 100];
        let center = [0.5, 0.5];
        let axis = [0.5, 0.0];
        let right_pixel = [75.0, 60.0];
        let left_pixel = [25.0, 60.0];
        let left_source = symmetry_point(right_pixel, dimensions, center, axis, SymmetryMode::Mirror, 6, false, true);
        let left_unchanged = symmetry_point(left_pixel, dimensions, center, axis, SymmetryMode::Mirror, 6, false, true);
        let right_source = symmetry_point(left_pixel, dimensions, center, axis, SymmetryMode::Mirror, 6, false, false);
        let right_unchanged = symmetry_point(right_pixel, dimensions, center, axis, SymmetryMode::Mirror, 6, false, false);
        assert!((left_source[0] - 25.0).abs() < 1e-3 && (left_source[1] - 60.0).abs() < 1e-3);
        assert_eq!(left_unchanged, left_pixel);
        assert!((right_source[0] - 75.0).abs() < 1e-3 && (right_source[1] - 60.0).abs() < 1e-3);
        assert_eq!(right_unchanged, right_pixel);
    }

    #[test]
    fn symmetry_central_sector_left_is_left_on_screen() {
        let dimensions = [100, 100];
        let center = [0.5, 0.5];
        let axis = [0.5, 0.0];
        let left_sample = [40.0, 30.0];
        let right_sample = [60.0, 30.0];
        let mapped_left = symmetry_point(left_sample, dimensions, center, axis, SymmetryMode::Central, 4, true, true);
        let mapped_right = symmetry_point(right_sample, dimensions, center, axis, SymmetryMode::Central, 4, true, true);
        assert!((mapped_left[0] - 40.0).abs() < 1e-3 && (mapped_left[1] - 30.0).abs() < 1e-3);
        assert!((mapped_right[0] - 40.0).abs() < 1e-3 && (mapped_right[1] - 30.0).abs() < 1e-3);
    }

    struct PlainSpatialSource;

    impl UpstreamRequests for PlainSpatialSource {
        fn input(&self, slot: usize, request: RenderRequest) -> Result<std::sync::Arc<Packet>, String> {
            assert_eq!(slot, 0);
            let mut pixels = Vec::new();
            for _y in request.region.y..request.region.y + request.region.height {
                for x in request.region.x..request.region.x + request.region.width {
                    pixels.push(Pixel::from_straight([x as f32 / 3.0, 0.0, 0.0, 1.0]));
                }
            }
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
            packet.set_raster_info(RasterInfo::new(RasterFormat::rgba32f(Some([4, 4])), [4, 4])?)?;
            Ok(std::sync::Arc::new(packet))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<std::sync::Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(Some(raster_output("raster", RasterFormat::rgba32f(Some([4, 4]))))) }
    }

    fn eval_plain(op: NodeOp) -> Packet {
        let mut graph = composition_core::Graph::new();
        let id = graph.add(op, "Spatial").unwrap();
        let request = RenderRequest { region: Region { x: 0, y: 0, width: 4, height: 4 }, frame: 1, canvas: (4, 4) };
        RasterFxKernel.evaluate(graph.node(id).unwrap(), 0, request, &PlainSpatialSource).unwrap()
    }

    #[test]
    fn four_points_uses_manual_coordinates_without_point_channels() {
        let mut op = NodeOp::four_points_default();
        if let NodeOp::FourPoints { corner_names, .. } = &mut op { corner_names[0] = "absent.top_left".into(); }
        let result = eval_plain(op);
        let raster = result.raster(RASTER_CHANNEL).unwrap();
        for x in 0..4 { assert!((raster.pixels[x].rgba[0] - x as f32 / 3.0).abs() < 1e-5); }
    }

    #[test]
    fn symmetry_uses_manual_coordinates_without_point_channels() {
        let mut op = NodeOp::symmetry_default();
        if let NodeOp::Symmetry { center_name, axis_name, .. } = &mut op {
            *center_name = "absent.center".into();
            *axis_name = "absent.axis".into();
        }
        let result = eval_plain(op);
        let raster = result.raster(RASTER_CHANNEL).unwrap();
        assert!((raster.pixels[3].rgba[0] - raster.pixels[0].rgba[0]).abs() < 1e-5);
        assert!((raster.pixels[7].rgba[0] - raster.pixels[4].rgba[0]).abs() < 1e-5);
    }

    #[test]
    fn line_uses_manual_coordinates_without_point_channels() {
        let mut op = NodeOp::line_default();
        if let NodeOp::Line { first, second, first_name, second_name, width, .. } = &mut op {
            *first = [0.5, 2.5];
            *second = [3.5, 2.5];
            *first_name = "absent.first".into();
            *second_name = "absent.second".into();
            *width = 2.0;
        }
        let result = eval_plain(op);
        let raster = result.raster(RASTER_CHANNEL).unwrap();
        assert!(raster.pixels[2 * 4 + 1].rgba[1] > 0.9);
    }

    #[test]
    fn named_spatial_point_is_opt_in_and_falls_back_when_missing() {
        let mut packet = Packet::new();
        packet.insert("track", Channel::Point([2.0, 3.0])).unwrap();
        let fallback = [0.2, 0.4];
        assert_eq!(resolved_point(&packet, "", fallback, [0.25, 0.25], 64.0), fallback);
        assert_eq!(resolved_point(&packet, "other", fallback, [0.25, 0.25], 64.0), fallback);
        assert_eq!(resolved_point(&packet, "track", fallback, [0.25, 0.25], 64.0), [0.5, 0.75]);
    }
}
