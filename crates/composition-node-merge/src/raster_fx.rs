use composition_core::{AlphaMode, AlphaMultiplyMode, MergeOperation, Node, NodeOp, Pixel, Profile, RasterFormat, RasterInfo, SymmetryMode, merge_pixel};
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

fn mapped_homography(h: [f64; 8], uv: [f32; 2], dimensions: [u32; 2]) -> Option<[f32; 2]> {
    let (x, y) = (uv[0] as f64, uv[1] as f64);
    let denominator = h[6]*x + h[7]*y + 1.0;
    if denominator.abs() < 1e-12 { return None; }
    let u = (h[0]*x + h[1]*y + h[2]) / denominator;
    let v = (h[3]*x + h[4]*y + h[5]) / denominator;
    if !u.is_finite() || !v.is_finite() { return None; }
    Some([(u as f32)*dimensions[0] as f32-0.5, (v as f32)*dimensions[1] as f32-0.5])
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
        if (cross >= 0.0) == source_left { return position; }
        let projection = direction[0]*r[0] + direction[1]*r[1];
        return [cx + 2.0*projection*direction[0] - r[0], cy + 2.0*projection*direction[1] - r[1]];
    }
    let sign = if source_left { 1.0 } else { -1.0 };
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
    let points = &profile.points;
    if points.is_empty() { return 1.0; }
    if x <= points[0][0] { return points[0][1].clamp(0.0, 1.0) as f32; }
    if x >= points[points.len()-1][0] { return points[points.len()-1][1].clamp(0.0, 1.0) as f32; }
    for pair in points.windows(2) {
        if x <= pair[1][0] {
            let t = ((x-pair[0][0])/(pair[1][0]-pair[0][0])).clamp(0.0, 1.0);
            let smooth = t*t*(3.0-2.0*t);
            return (pair[0][1]*(1.0-smooth)+pair[1][1]*smooth).clamp(0.0, 1.0) as f32;
        }
    }
    1.0
}

fn line_pixel(base: Pixel, p: [f32; 2], first: [f32; 2], second: [f32; 2], segments: [bool; 3], width: f32, color: [f32; 4], operation: MergeOperation, opacity: &Profile) -> Pixel {
    let vector = [second[0]-first[0], second[1]-first[1]];
    let norm = vector[0]*vector[0]+vector[1]*vector[1];
    if norm < 1e-8 { return base; }
    let diff = [p[0]-first[0], p[1]-first[1]];
    let t = (diff[0]*vector[0]+diff[1]*vector[1])/norm;
    let section = if t < 0.0 { 0 } else if t <= 1.0 { 1 } else { 2 };
    if !segments[section] { return base; }
    let distance_signed = (vector[0]*diff[1]-vector[1]*diff[0])/norm.sqrt();
    let coverage = (0.5*width+0.5-distance_signed.abs()).clamp(0.0, 1.0);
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
        let needs_full = matches!(node.op, NodeOp::FourPoints { .. } | NodeOp::Symmetry { .. });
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
        let homography = if let NodeOp::FourPoints { corners } = &node.op { Some(solve_homography(*corners).ok_or("4Points requires a non-degenerate quadrilateral")?) } else { None };
        let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Raster FX ROI exceeds address space")?;
        let mut pixels = Vec::with_capacity(count);
        for y in request.region.y..request.region.y+request.region.height {
            for x in request.region.x..request.region.x+request.region.width {
                let uv = [(x as f32+0.5)/dimensions[0] as f32, (y as f32+0.5)/dimensions[1] as f32];
                let at = [x as f32+0.5, y as f32+0.5];
                let transformed = match &node.op {
                    NodeOp::Flip { horizontal, vertical } => {
                        let sx = if *horizontal { dimensions[0]-1-x } else { x };
                        let sy = if *vertical { dimensions[1]-1-y } else { y };
                        sample(Some(raster), sx, sy, crop)
                    }
                    NodeOp::FourPoints { .. } => mapped_homography(homography.expect("computed"), uv, dimensions).map(|p| bilinear(raster, p, crop)).unwrap_or(Pixel { rgba: [0.0; 4] }),
                    NodeOp::Symmetry { mode, center, axis, sides, sway, source_left } => {
                        let pt = symmetry_point(at, dimensions, *center, *axis, *mode, *sides, *sway, *source_left);
                        bilinear(raster, [pt[0]-0.5, pt[1]-0.5], crop)
                    }
                    NodeOp::ChannelShuffle { shuffle } => shuffle_pixel(sample(Some(raster), x, y, crop), shuffle),
                    NodeOp::AlphaMult { mode } => alpha_pixel(sample(Some(raster), x, y, crop), *mode),
                    NodeOp::Line { first, second, segments, width, rgba, operation, opacity } => line_pixel(sample(Some(raster), x, y, crop), at, *first, *second, *segments, *width, *rgba, *operation, opacity),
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
        let at = line_pixel(blank,[5.0,0.0],[0.0,0.0],[10.0,0.0],[false,true,false],2.0,[1.0;4],MergeOperation::Over,&profile);
        assert_eq!(at.rgba, [1.0;4]);
        let beyond = line_pixel(blank,[15.0,0.0],[0.0,0.0],[10.0,0.0],[false,true,false],2.0,[1.0;4],MergeOperation::Over,&profile);
        assert_eq!(beyond.rgba, [0.0;4]);
    }

    #[test]
    fn symmetry_mirror_side() {
        let dimensions = [100,100];
        let source = symmetry_point([75.0,60.0],dimensions,[0.5,0.5],[0.5,0.0],SymmetryMode::Mirror,6,false,false);
        assert!((source[0]-25.0).abs()<1e-3 && (source[1]-60.0).abs()<1e-3);
    }
}
