use composition_core::{merge_pixel, MergeOperation, CurveMode, Node, NodeOp, ParticleDensity, ParticleEmitterSource, ParticleRenderMode, ParticleAttribute, ParticleSampleChannel, ParticleModifyOperation, Pixel, PolyData};
use composition_node_api::{Channel, Packet, Particle, ParticleSystem, Raster, RasterFormat, RasterInfo, Region, RenderRequest, UpstreamRequests, PARTICLES_CHANNEL, RASTER_CHANNEL};
use std::sync::Arc;
use rayon::prelude::*;

fn hash(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xbf58476d1ce4e5b9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn random(seed: u64, counter: u64) -> f32 {
    ((hash(seed ^ counter.wrapping_mul(0x9e3779b97f4a7c15)) >> 40) as f32) / 16777216.0
}

#[derive(Clone, Debug)]
struct CurveSegment {
    a: [f32; 2],
    b: [f32; 2],
    ca: [f32; 4],
    cb: [f32; 4],
    native: Option<(Arc<craft_nurbs::NurbsPath>, f64, f64, f32, bool)>,
}

fn lerp_rgba(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|index| a[index] * (1.0 - t) + b[index] * t)
}

fn native_birth_color(path: &craft_nurbs::NurbsPath, u: f64, hsv: bool) -> Option<[f32; 4]> {
    let color = path.evaluate_color(u.clamp(0.0, 1.0), hsv).ok()?;
    Some([decode_srgb(color[0] as f32), decode_srgb(color[1] as f32), decode_srgb(color[2] as f32), color[3].clamp(0.0, 1.0) as f32])
}

fn sample_nurbs(output: &mut Vec<CurveSegment>, path: &craft_nurbs::NurbsPath, samples: usize, alpha: f32, hsv: bool, xf: impl Fn([f32; 2]) -> [f32; 2]) {
    let source = Arc::new(path.clone());
    let mut previous: Option<([f32; 2], [f32; 4], f64)> = None;
    for index in 0..=samples {
        let u = index as f64 / samples as f64;
        let (Ok(point), Some(mut color)) = (source.evaluate(u), native_birth_color(&source, u, hsv)) else { previous = None; continue; };
        color[3] *= alpha;
        let position = xf([point.x as f32, point.y as f32]);
        if let Some((before, before_color, before_u)) = previous {
            if add_curve_segment(output, before, position, before_color, color) {
                if let Some(segment) = output.last_mut() { segment.native = Some((Arc::clone(&source), before_u, u, alpha, hsv)); }
            }
        }
        previous = Some((position, color, u));
    }
}

fn add_curve_segment(output: &mut Vec<CurveSegment>, a: [f32; 2], b: [f32; 2], ca: [f32; 4], cb: [f32; 4]) -> bool {
    if a.iter().chain(b.iter()).chain(ca.iter()).chain(cb.iter()).all(|x| x.is_finite()) && (b[0] - a[0]).hypot(b[1] - a[1]) > 1.0e-6 {
        output.push(CurveSegment { a, b, ca, cb, native: None });
        true
    } else { false }
}

fn poly_segments(curve: &PolyData, output: &mut Vec<CurveSegment>) {
    let colors: Vec<[f32; 4]> = curve.vertices.iter().map(|vertex| vertex.rgba.or(curve.fill_rgba).unwrap_or([1.0; 4])).collect();
    if curve.mode == CurveMode::Nurbs && curve.vertices.len() >= 2 {
        if let Ok(path) = curve.native_path(curve.fill_rgba.unwrap_or([1.0; 4])) {
            let samples = (curve.vertices.len() * 64).clamp(256, 4096);
            sample_nurbs(output, &path, samples, 1.0, curve.colored.as_ref().is_some_and(|style| style.interpolation == craft_nurbs::colored::ColorMode::Hsv), |point| point);
            if !output.is_empty() { return; }
        }
    }
    for (i, pair) in curve.vertices.windows(2).enumerate() { add_curve_segment(output, pair[0].point, pair[1].point, colors[i], colors[i + 1]); }
    if curve.closed && curve.vertices.len() > 2 {
        add_curve_segment(output, curve.vertices.last().unwrap().point, curve.vertices[0].point, *colors.last().unwrap(), colors[0]);
    }
}

/// Native control colors are encoded sRGB; particle colors are linear.
fn decode_srgb(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn curve_segments(source: &Packet, name: &str) -> Vec<CurveSegment> {
    let mut output = Vec::new();
    for channel in source.channels().values() {
        match channel {
            Channel::Curve(curve) if name.is_empty() || curve.name == name => poly_segments(curve, &mut output),
            Channel::Curves(curves) => { for curve in curves.iter().filter(|curve| name.is_empty() || curve.name == name) { poly_segments(curve, &mut output); } },
            Channel::NativeCurves(files) => {
                for file in files.iter() {
                    for record in file.curves.iter().filter(|record| record.curve.visible && (name.is_empty() || record.name == name)) {
                        let path = &record.curve.path;
                        let samples = (path.controls().len() * 64).clamp(256, 4096);
                        sample_nurbs(&mut output, path, samples, record.curve.opacity, record.curve.colored.as_ref().is_some_and(|style| style.interpolation == craft_nurbs::colored::ColorMode::Hsv), |point| {
                            let world = record.curve.xf * craft_nurbs::geom::Point::new(point[0] as f64, point[1] as f64);
                            [world.x as f32, world.y as f32]
                        });
                    }
                }
            }
            _ => {},
        }
    }
    output
}

fn sample_point(source: &Packet, name: &str) -> [f32; 2] {
    if !name.is_empty() {
        return source.point(name).or_else(|| source.point(&format!("points.{name}"))).unwrap_or([0.0, 0.0]);
    }
    source.channels().values().find_map(|channel| match channel { Channel::Point(point) => Some(*point), Channel::PointRgba { position, .. } => Some(*position), _ => None }).unwrap_or([0.0, 0.0])
}

#[derive(Clone, Copy)]
struct RasterSample {
    position: [f32; 2],
    weight: f32,
    rgba: [f32; 4],
}

fn raster_candidates(source: &Packet, density: ParticleDensity) -> Vec<RasterSample> {
    let raster = source.raster(RASTER_CHANNEL).or_else(|_| source.raster("RGBA"));
    let Ok(raster) = raster else { return Vec::new(); };
    let mut positions = Vec::new();
    for (index, pixel) in raster.pixels.iter().enumerate() {
        // Input raster is premultiplied linear RGBA. Particle birth color is
        // straight linear RGBA: never multiply premultiplication in twice.
        let rgba = pixel.straight();
        let alpha = rgba[3].clamp(0.0, 1.0);
        let weight = match density {
            ParticleDensity::Alpha => alpha,
            ParticleDensity::Luminance => (0.2126 * rgba[0] + 0.7152 * rgba[1] + 0.0722 * rgba[2]).max(0.0) * alpha,
        };
        if weight > 0.0 && weight.is_finite() {
            let width = raster.region.width as usize;
            positions.push(RasterSample { position: [(raster.region.x as usize + index % width) as f32, (raster.region.y as usize + index / width) as f32], weight, rgba });
        }
    }
    positions
}

/// Resolve the geometry request independently from the particle state. A single
/// input may carry both, or a second optional input can carry geometry only.
fn geometry_request(source: ParticleEmitterSource, region: &[u32; 4], request: RenderRequest) -> RenderRequest {
    if source != ParticleEmitterSource::Raster {
        return RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..request };
    }
    let x = region[0].min(request.canvas.0.saturating_sub(1));
    let y = region[1].min(request.canvas.1.saturating_sub(1));
    RenderRequest { region: Region { x, y, width: region[2].min(request.canvas.0.saturating_sub(x)).max(1), height: region[3].min(request.canvas.1.saturating_sub(y)).max(1) }, ..request }
}

/// Store cumulative weights so emitter sampling is O(log N), not O(N) for
/// every emitted particle. Return original entries in deterministic order.
fn cumulative(weights: impl Iterator<Item = f32>) -> (Vec<f32>, f32) {
    let mut sums = Vec::new();
    let mut total = 0.0_f32;
    for weight in weights {
        total += weight.max(0.0);
        sums.push(total);
    }
    (sums, total)
}

fn pick_weighted(sums: &[f32], total: f32, ratio: f32) -> Option<usize> {
    if sums.is_empty() || total <= 0.0 || !total.is_finite() { return None; }
    Some(sums.partition_point(|&entry| entry < ratio * total).min(sums.len() - 1))
}

fn emit(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::ParticleEmit { source, source_name, system_name, rate, seed, speed, direction, spread, lifetime, size, acceleration, color, transform, region, density } = &node.op else { unreachable!() };
    let has_primary = node.inputs.first().and_then(|input| *input).is_some();
    let has_geometry = node.inputs.get(1).copied().flatten().is_some();
    let source_request = geometry_request(*source, region, request);
    let primary = if has_primary { Some(upstream.input(0, request)?) } else { None };
    let secondary = if has_geometry { Some(upstream.input(1, request)?) } else { None };
    let sampled = if *source == ParticleEmitterSource::Raster {
        if has_geometry { Some(upstream.input(1, source_request)?) }
        else if has_primary { Some(upstream.input(0, source_request)?) } else { None }
    } else { None };
    let geometry = sampled.as_deref().or(secondary.as_deref()).or(primary.as_deref());
    let system_input = primary.as_deref().and_then(Packet::particles).or_else(|| secondary.as_deref().and_then(Packet::particles));
    let mut system = system_input.cloned().unwrap_or_else(|| {
        let mut created = ParticleSystem::empty(if system_name.is_empty() { node.name.clone() } else { system_name.clone() });
        created.transform = *transform;
        created
    });
    // An existing system owns its transform and identity. Re-evaluating an
    // emitter must not reset either or transform the old particles twice.
    let empty = Packet::new();
    let geometry = geometry.unwrap_or(&empty);
    let point = if *source == ParticleEmitterSource::Point { sample_point(geometry, source_name) } else { [0.0, 0.0] };
    let point_rgba = if *source == ParticleEmitterSource::Point {
        let selected = if source_name.is_empty() { geometry.channels().values().find(|value| matches!(value, Channel::PointRgba { .. })) }
            else { geometry.channel(source_name).or_else(|| geometry.channel(&format!("points.{source_name}"))) };
        match selected { Some(Channel::PointRgba { rgba, .. }) => *rgba, _ => [1.0; 4] }
    } else { [1.0; 4] };
    let segments = if *source == ParticleEmitterSource::Curve { curve_segments(geometry, source_name) } else { Vec::new() };
    let segment_lengths: Vec<f32> = segments.iter().map(|segment| (segment.b[0] - segment.a[0]).hypot(segment.b[1] - segment.a[1])).collect();
    let (segment_sums, segment_total) = cumulative(segment_lengths.iter().copied());
    let raster = if *source == ParticleEmitterSource::Raster { raster_candidates(geometry, *density) } else { Vec::new() };
    let (raster_sums, raster_total) = cumulative(raster.iter().map(|sample| sample.weight));
    let frame_seed = hash(*seed ^ node.id.rotate_left(17) ^ (request.frame as i64 as u64).rotate_left(32));
    let limit = (*rate as usize).min(1_000_000_usize.saturating_sub(system.particles.len()));
    let generate = |index: usize| -> Option<Particle> {
        let index = index as u64;
        let fraction = random(frame_seed, index * 5);
        let picked = match source {
            ParticleEmitterSource::Point => Some((point, *direction, point_rgba)),
            ParticleEmitterSource::Curve => pick_weighted(&segment_sums, segment_total, fraction).and_then(|at| {
                let segment = &segments[at];
                let length = segment_lengths[at];
                if length <= 1.0e-6 { return None; }
                let previous = if at == 0 { 0.0 } else { segment_sums[at - 1] };
                let u = ((fraction * segment_total - previous) / length).clamp(0.0, 1.0);
                let dx = (segment.b[0] - segment.a[0]) / length;
                let dy = (segment.b[1] - segment.a[1]) / length;
                let inherited_color = if let Some((path, start, end, opacity, hsv)) = &segment.native {
                    let mut rgba = native_birth_color(path, start + f64::from(u) * (end - start), *hsv)?;
                    rgba[3] *= opacity;
                    rgba
                } else { lerp_rgba(segment.ca, segment.cb, u) };
                Some(([segment.a[0] + u * (segment.b[0] - segment.a[0]), segment.a[1] + u * (segment.b[1] - segment.a[1])], dy.atan2(dx) + std::f32::consts::FRAC_PI_2 + *direction, inherited_color))
            }),
            ParticleEmitterSource::Raster => pick_weighted(&raster_sums, raster_total, fraction).map(|at| {
                let sample = raster[at];
                ([sample.position[0] + random(frame_seed, index * 5 + 1), sample.position[1] + random(frame_seed, index * 5 + 2)], *direction, sample.rgba)
            }),
        };
        let (position, angle, inherited_color) = picked?;
        let angle = angle + (random(frame_seed, index * 5 + 3) - 0.5) * *spread;
        Some(Particle { mass: 1.0,
            id: hash(frame_seed ^ index),
            name: format!("{}_{}_{}", node.name, request.frame, index),
            position,
            velocity: [angle.cos() * *speed, angle.sin() * *speed],
            acceleration: *acceleration,
            size: *size,
            age: 0.0,
            born: request.frame as f32,
            lifetime: *lifetime,
            // Birth tint is only an initial attribute: future simulation nodes
            // remain free to modify it, just like position, size, and velocity.
            color: std::array::from_fn(|channel| inherited_color[channel] * color[channel]),
        })
    };
    // Rayon uses a shared pool; no per-frame threads or nested worker pool.
    // Indexed collect preserves order regardless of worker scheduling.
    let born: Vec<Option<Particle>> = if limit >= 512 {
        (0..limit).into_par_iter().map(generate).collect()
    } else { (0..limit).map(generate).collect() };
    system.particles.extend(born.into_iter().flatten());
    // The emitter's output is geometry, not the 1x1 raster used to probe the
    // previous particle state. Preserve geometry supplied by either input.
    let mut result = Packet::new();
    for source in [primary.as_deref(), secondary.as_deref()].into_iter().flatten() {
        for (name, channel) in source.channels() {
            if result.channel(name).is_none() { result.insert(name.clone(), channel.clone())?; }
        }
    }
    result.set_particles(Arc::new(system))?;
    Ok(result)
}

fn inverse_sample_matrix(matrix: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let m = matrix.map(|row| row.map(f64::from));
    let [[a,b,c],[d,e,f],[g,h,i]] = m;
    let adj = [[e*i-f*h,c*h-b*i,b*f-c*e],[f*g-d*i,a*i-c*g,c*d-a*f],[d*h-e*g,b*g-a*h,a*e-b*d]];
    let determinant = a*adj[0][0]+b*adj[1][0]+c*adj[2][0];
    if !determinant.is_finite() || determinant == 0.0 { return None; }
    let inverse = adj.map(|row| row.map(|value| (value / determinant) as f32));
    inverse.iter().flatten().all(|value| value.is_finite()).then_some(inverse)
}

fn particle_sample(raster: &Raster, position: [f32; 2]) -> Option<[f32; 4]> {
    let x = position[0] - raster.region.x as f32;
    let y = position[1] - raster.region.y as f32;
    if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 || x >= raster.region.width as f32 || y >= raster.region.height as f32 { return None; }
    let pixel = raster.pixels.get(y.floor() as usize * raster.region.width as usize + x.floor() as usize)?;
    Some(pixel.straight())
}

fn sample_components(rgba: [f32; 4], channel: ParticleSampleChannel, scale: f32) -> [f32; 4] {
    let values = match channel {
        ParticleSampleChannel::Rgba => rgba,
        ParticleSampleChannel::Red => [rgba[0]; 4],
        ParticleSampleChannel::Green => [rgba[1]; 4],
        ParticleSampleChannel::Blue => [rgba[2]; 4],
        ParticleSampleChannel::Alpha => [rgba[3]; 4],
        ParticleSampleChannel::Luminance => [0.2126*rgba[0] + 0.7152*rgba[1] + 0.0722*rgba[2]; 4],
    };
    values.map(|value| value * scale)
}

fn modify_value(value: f32, sample: f32, operation: ParticleModifyOperation) -> f32 {
    if !sample.is_finite() { return value; }
    let result = match operation {
        ParticleModifyOperation::Add => value + sample,
        ParticleModifyOperation::Subtract => value - sample,
        ParticleModifyOperation::Multiply => value * sample,
        ParticleModifyOperation::Divide if sample != 0.0 => value / sample,
        ParticleModifyOperation::Divide => return value,
        ParticleModifyOperation::Replace => sample,
    };
    if result.is_finite() { result } else { value }
}

fn modify_particle(particle: &mut Particle, attribute: ParticleAttribute, sample: [f32; 4], operation: ParticleModifyOperation) {
    let apply = |value: &mut f32, index: usize| *value = modify_value(*value, sample[index], operation);
    match attribute {
        ParticleAttribute::Position | ParticleAttribute::Velocity | ParticleAttribute::Acceleration => {
            let vector = match attribute {
                ParticleAttribute::Position => &mut particle.position,
                ParticleAttribute::Velocity => &mut particle.velocity,
                _ => &mut particle.acceleration,
            };
            for (index, value) in vector.iter_mut().enumerate() { apply(value, index); }
        }
        ParticleAttribute::Color => { for (index, value) in particle.color.iter_mut().enumerate() { apply(value, index); } }
        ParticleAttribute::Mass => {
            let mass = modify_value(particle.mass, sample[0], operation);
            if mass > 0.0 { particle.mass = mass; }
        }
        ParticleAttribute::Size => { particle.size = modify_value(particle.size, sample[0], operation).max(0.0); }
        ParticleAttribute::Lifetime => {
            let lifetime = modify_value(particle.lifetime, sample[0], operation);
            if lifetime > 0.0 { particle.lifetime = lifetime; }
        }
    }
}

fn modify(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::ParticleModify { activate, attribute, channel, scale, operation } = &node.op else { unreachable!() };
    let primary = upstream.input(0, request)?;
    if !activate { return Ok((*primary).clone()); }
    let source = primary.particles().ok_or("Particle Modify requires particles on input 1")?;
    if source.particles.is_empty() { return Ok((*primary).clone()); }
    let dimensions = upstream.input_output_description(1)?.as_ref().and_then(super::description_size).or_else(|| upstream.project_canvas()).unwrap_or([request.canvas.0, request.canvas.1]);
    let [width, height] = dimensions;
    let raster_request = RenderRequest { canvas: (width, height), region: Region { x: 0, y: 0, width, height }, ..request };
    let sampled = upstream.input(1, raster_request)?;
    let raster_name = if sampled.raster(RASTER_CHANNEL).is_ok() { RASTER_CHANNEL } else { "RGBA" };
    let raster = sampled.raster(raster_name)?;
    let raster_matrix = sampled.channel_transform(raster_name).unwrap_or(composition_node_api::IDENTITY_MATRIX);
    let inverse = inverse_sample_matrix(raster_matrix).ok_or("Particle Modify sample raster has a singular transform")?;
    let system_matrix = composition_node_api::matrix_multiply(primary.channel_transform(PARTICLES_CHANNEL).unwrap_or(composition_node_api::IDENTITY_MATRIX), source.transform);
    let to_raster = composition_node_api::matrix_multiply(inverse, system_matrix);
    let mut system = source.clone();
    let update = |particle: &mut Particle| {
        let position = transformed(to_raster, particle.position);
        if let Some(rgba) = particle_sample(raster, position) {
            modify_particle(particle, *attribute, sample_components(rgba, *channel, *scale), *operation);
        }
    };
    if system.particles.len() >= 512 { system.particles.par_iter_mut().for_each(update); }
    else { system.particles.iter_mut().for_each(update); }
    let mut packet = (*primary).clone();
    packet.set_particles(Arc::new(system))?;
    Ok(packet)
}

fn simulate(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::ParticleSimulate { time_step, substeps, acceleration } = &node.op else { unreachable!() };
    let upstream = upstream.input(0, request)?;
    let mut system = upstream.particles().cloned().unwrap_or_else(|| ParticleSystem::empty(node.name.clone()));
    let step = *time_step / *substeps as f32;
    let advance = |particle: &mut Particle| {
        for _ in 0..*substeps {
            particle.velocity[0] += (particle.acceleration[0] + acceleration[0] / particle.mass) * step;
            particle.velocity[1] += (particle.acceleration[1] + acceleration[1] / particle.mass) * step;
            particle.position[0] += particle.velocity[0] * step;
            particle.position[1] += particle.velocity[1] * step;
        }
        particle.age += *time_step;
    };
    if system.particles.len() >= 512 { system.particles.par_iter_mut().for_each(advance); }
    else { system.particles.iter_mut().for_each(advance); }
    system.particles.retain(|particle| particle.age < particle.lifetime && particle.position.iter().chain(particle.velocity.iter()).all(|value| value.is_finite()));
    let mut packet = (*upstream).clone();
    packet.set_particles(Arc::new(system))?;
    Ok(packet)
}

fn transformed(matrix: [[f32; 3]; 3], position: [f32; 2]) -> [f32; 2] {
    let x = matrix[0][0] * position[0] + matrix[0][1] * position[1] + matrix[0][2];
    let y = matrix[1][0] * position[0] + matrix[1][1] * position[1] + matrix[1][2];
    let w = matrix[2][0] * position[0] + matrix[2][1] * position[1] + matrix[2][2];
    if w.abs() < 1.0e-8 { return [f32::NAN, f32::NAN]; }
    [x / w, y / w]
}

fn draw_pixel(pixels: &mut [Pixel], region: Region, position: [i32; 2], coverage: f32, color: [f32; 4]) {
    let x = position[0] - region.x as i32;
    let y = position[1] - region.y as i32;
    if x < 0 || y < 0 || x >= region.width as i32 || y >= region.height as i32 { return; }
    let at = y as usize * region.width as usize + x as usize;
    let mut color = color;
    color[3] = (color[3] * coverage).clamp(0.0, 1.0);
    let foreground = Pixel::from_straight(color);
    let background = pixels[at];
    pixels[at] = Pixel { rgba: [
        foreground.rgba[0] + background.rgba[0] * (1.0 - foreground.rgba[3]),
        foreground.rgba[1] + background.rgba[1] * (1.0 - foreground.rgba[3]),
        foreground.rgba[2] + background.rgba[2] * (1.0 - foreground.rgba[3]),
        foreground.rgba[3] + background.rgba[3] * (1.0 - foreground.rgba[3]),
    ] };
}

/// Immutable projected primitive; each output stripe gets exclusive pixel storage.
/// Keeping per-stripe particle indices in input order preserves alpha blending.
#[derive(Clone, Copy, Default)]
struct ParticleFalloff { circle: f32, streak: f32, center: f32 }

#[derive(Clone, Copy)]
struct DrawParticle {
    center: [f32; 2],
    tail: [f32; 2],
    head: [f32; 2],
    radius: f32,
    color: [f32; 4],
    extent: f32,
}

fn project_particle(particle: &Particle, matrix: [[f32; 3]; 3], mode: ParticleRenderMode, size_scale: f32, velocity_scale: f32, streak_center: f32) -> Option<DrawParticle> {
    let center = transformed(matrix, particle.position);
    if !center.iter().all(|value| value.is_finite()) { return None; }
    let half_velocity = [particle.velocity[0] * velocity_scale * 0.5, particle.velocity[1] * velocity_scale * 0.5];
    let before = transformed(matrix, [particle.position[0] - half_velocity[0], particle.position[1] - half_velocity[1]]);
    let after = transformed(matrix, [particle.position[0] + half_velocity[0], particle.position[1] + half_velocity[1]]);
    if mode == ParticleRenderMode::Streaks && (!before.iter().all(|value| value.is_finite()) || !after.iter().all(|value| value.is_finite())) { return None; }
    // The particle is the configurable peak position along the *entire* stroke,
    // not necessarily its midpoint. A fixed total span preserves velocity scale.
    let peak = streak_center.clamp(0.0, 1.0);
    let span = [after[0] - before[0], after[1] - before[1]];
    let tail = [center[0] - span[0] * peak, center[1] - span[1] * peak];
    let head = [center[0] + span[0] * (1.0 - peak), center[1] + span[1] * (1.0 - peak)];
    let radius = (particle.size * size_scale).clamp(0.0, 4096.0);
    let extent = match mode {
        ParticleRenderMode::Points => 1.0,
        ParticleRenderMode::Circles => radius + 2.0,
        ParticleRenderMode::Streaks => (radius * 0.5).max(0.5) + (center[0] - tail[0]).hypot(center[1] - tail[1]).max((center[0] - head[0]).hypot(center[1] - head[1])) + 2.0,
    };
    Some(DrawParticle { center, tail, head, radius, color: particle.color, extent })
}

fn draw_particle(pixels: &mut [Pixel], region: Region, particle: &DrawParticle, mode: ParticleRenderMode, falloff: ParticleFalloff) {
    let center = particle.center;
    let color = particle.color;
    match mode {
        ParticleRenderMode::Points => draw_pixel(pixels, region, [center[0].floor() as i32, center[1].floor() as i32], 1.0, color),
        ParticleRenderMode::Circles => {
            let radius = particle.radius.max(0.5);
            for y in ((center[1] - radius - 1.0).floor() as i32).max(region.y as i32)..=((center[1] + radius + 1.0).ceil() as i32).min((region.y + region.height - 1) as i32) {
                for x in ((center[0] - radius - 1.0).floor() as i32).max(region.x as i32)..=((center[0] + radius + 1.0).ceil() as i32).min((region.x + region.width - 1) as i32) {
                    let distance = (x as f32 + 0.5 - center[0]).hypot(y as f32 + 0.5 - center[1]);
                    let edge = (radius + 0.5 - distance).clamp(0.0, 1.0);
                    let fade = (1.0 - distance / radius).clamp(0.0, 1.0);
                    let coverage = edge * (1.0 - falloff.circle + falloff.circle * fade);
                    if coverage > 0.0 { draw_pixel(pixels, region, [x, y], coverage, color); }
                }
            }
        }
        ParticleRenderMode::Streaks => {
            let tail = particle.tail;
            let head = particle.head;
            let vector = [head[0] - tail[0], head[1] - tail[1]];
            let length_squared = vector[0] * vector[0] + vector[1] * vector[1];
            let half_width = (particle.radius * 0.5).max(0.5);
            let padding = half_width + 1.0;
            let start_y = ((tail[1].min(head[1]) - padding).floor() as i32).max(region.y as i32);
            let end_y = ((tail[1].max(head[1]) + padding).ceil() as i32).min((region.y + region.height - 1) as i32);
            let falloff_strength = falloff.streak.clamp(0.0, 1.0);
            for y in start_y..=end_y {
                let scan_y = y as f32 + 0.5;
                let (span_min, span_max) = if vector[1].abs() > 1.0e-6 {
                    let a = ((scan_y - padding - tail[1]) / vector[1]).clamp(0.0, 1.0);
                    let b = ((scan_y + padding - tail[1]) / vector[1]).clamp(0.0, 1.0);
                    (tail[0] + a.min(b) * vector[0], tail[0] + a.max(b) * vector[0])
                } else {
                    if (scan_y - tail[1]).abs() > padding { continue; }
                    (tail[0].min(head[0]), tail[0].max(head[0]))
                };
                let start_x = ((span_min.min(span_max) - padding).floor() as i32).max(region.x as i32);
                let end_x = ((span_min.max(span_max) + padding).ceil() as i32).min((region.x + region.width - 1) as i32);
                for x in start_x..=end_x {
                    let delta = [x as f32 + 0.5 - tail[0], scan_y - tail[1]];
                    let along = if length_squared > 1.0e-8 { ((delta[0] * vector[0] + delta[1] * vector[1]) / length_squared).clamp(0.0, 1.0) } else { falloff.center.clamp(0.0, 1.0) };
                    let closest = [tail[0] + along * vector[0], tail[1] + along * vector[1]];
                    let distance = (x as f32 + 0.5 - closest[0]).hypot(scan_y - closest[1]);
                    let edge = (half_width + 0.5 - distance).clamp(0.0, 1.0);
                    // Alpha peaks at the particle position and falls independently
                    // to each endpoint. The edge positions 0/1 are valid peaks too.
                    let peak = falloff.center.clamp(0.0, 1.0);
                    let peak_fade = if along <= peak {
                        if peak > 0.0 { along / peak } else { 1.0 }
                    } else if peak < 1.0 { (1.0 - along) / (1.0 - peak) } else { 1.0 };
                    let coverage = edge * (falloff_strength + (1.0 - falloff_strength) * peak_fade.clamp(0.0, 1.0));
                    if coverage > 0.0 { draw_pixel(pixels, region, [x, y], coverage, color); }
                }
            }
        }
    }
}

fn render_particles(particles: &[Particle], matrix: [[f32; 3]; 3], region: Region, mode: ParticleRenderMode, size_scale: f32, velocity_scale: f32, falloff: ParticleFalloff, parallel: bool) -> Result<Vec<Pixel>, String> {
    if region.width == 0 || region.height == 0 { return Err("empty particle raster region".into()); }
    let width = region.width as usize;
    let count = width.checked_mul(region.height as usize).ok_or("particle raster too large")?;
    let mut pixels = vec![Pixel { rgba: [0.0; 4] }; count];
    if particles.is_empty() { return Ok(pixels); }
    let projected: Vec<Option<DrawParticle>> = if parallel && particles.len() >= 512 {
        particles.par_iter().map(|p| project_particle(p, matrix, mode, size_scale, velocity_scale, falloff.center)).collect()
    } else { particles.iter().map(|p| project_particle(p, matrix, mode, size_scale, velocity_scale, falloff.center)).collect() };
    const ROWS: usize = 64;
    let tiles = (region.height as usize).div_ceil(ROWS);
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); tiles];
    for (index, projected) in projected.iter().enumerate() {
        let Some(particle) = projected else { continue; };
        if particle.center[0] + particle.extent < region.x as f32 || particle.center[0] - particle.extent > region.x.saturating_add(region.width) as f32 { continue; }
        let low = (particle.center[1] - particle.extent).floor() as i64 - region.y as i64;
        let high = (particle.center[1] + particle.extent).ceil() as i64 - region.y as i64;
        if high < 0 || low >= region.height as i64 { continue; }
        let first = (low.max(0) as usize / ROWS).min(tiles - 1);
        let last = (high.max(0) as usize / ROWS).min(tiles - 1);
        for bin in &mut bins[first..=last] { bin.push(index); }
    }
    let paint = |tile: usize, output: &mut [Pixel]| {
        let y = region.y + (tile * ROWS) as u32;
        let local = Region { x: region.x, y, width: region.width, height: (output.len() / width) as u32 };
        for &index in &bins[tile] {
            if let Some(particle) = &projected[index] { draw_particle(output, local, particle, mode, falloff); }
        }
    };
    // Use the global Rayon pool. All writes are to non-overlapping row stripes,
    // preventing races and preserving exact per-pixel particle ordering.
    if parallel && particles.len() >= 512 && count >= 32_768 && tiles > 1 {
        pixels.par_chunks_mut(ROWS * width).enumerate().for_each(|(tile, output)| paint(tile, output));
    } else {
        for (tile, output) in pixels.chunks_mut(ROWS * width).enumerate() { paint(tile, output); }
    }
    Ok(pixels)
}

fn raster_at(raster: &Raster, region: Region) -> Vec<Pixel> {
    let mut pixels = vec![Pixel { rgba: [0.0; 4] }; region.width as usize * region.height as usize];
    for row in 0..region.height {
        let y = region.y + row;
        if y < raster.region.y || y >= raster.region.y + raster.region.height { continue; }
        for column in 0..region.width {
            let x = region.x + column;
            if x < raster.region.x || x >= raster.region.x + raster.region.width { continue; }
            pixels[(row * region.width + column) as usize] = raster.pixels[((y - raster.region.y) * raster.region.width + x - raster.region.x) as usize];
        }
    }
    pixels
}

fn render(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::ParticleRender { mode, size_scale, velocity_scale, circle_falloff, streak_falloff, streak_center, operation, apply_to_input, .. } = &node.op else { unreachable!() };
    let particle_request = RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..request };
    let particle_input = upstream.input(0, particle_request)?;
    let system = particle_input.particles().ok_or("ParticleRender requires a particles channel")?;
    let foreground = render_particles(&system.particles, system.transform, request.region, *mode, *size_scale, *velocity_scale, ParticleFalloff { circle: *circle_falloff, streak: *streak_falloff, center: *streak_center }, true)?;
    let wanted = if !*apply_to_input { None } else if *operation != MergeOperation::Over { Some(request.region) } else {
        let mut bounds: Option<[u32;4]> = None;
        for (i,pixel) in foreground.iter().enumerate() {
            if pixel.rgba[3] >= 1.0 { continue; }
            let x=request.region.x + (i % request.region.width as usize) as u32;
            let y=request.region.y + (i / request.region.width as usize) as u32;
            bounds=Some(match bounds { Some(b)=>[b[0].min(x),b[1].min(y),b[2].max(x+1),b[3].max(y+1)],None=>[x,y,x+1,y+1] });
        }
        bounds.map(|b|Region{x:b[0],y:b[1],width:b[2]-b[0],height:b[3]-b[1]})
    };
    let mut raster_input = None;
    if let Some(region)=wanted {
        let background_request=RenderRequest{region,..request};
        if node.inputs.get(1).copied().flatten().is_some() {
            raster_input=Some(upstream.input_image(1,background_request)?);
        }
        if !raster_input.as_ref().is_some_and(|p|p.raster(RASTER_CHANNEL).is_ok() || p.raster("RGBA").is_ok()) && (particle_input.raster(RASTER_CHANNEL).is_ok() || particle_input.raster("RGBA").is_ok()) {
            raster_input=Some(upstream.input_image(0,background_request)?);
        }
    }
    let base=raster_input.as_deref().and_then(|p|p.raster(RASTER_CHANNEL).or_else(|_|p.raster("RGBA")).ok());
    let pixels = if let Some(raster) = base {
        let mut pixels = raster_at(raster, request.region);
        pixels.par_iter_mut().zip(foreground.par_iter()).for_each(|(background, particle)| *background = merge_pixel(*particle, *background, *operation, 1.0));
        pixels
    } else { foreground };
    let mut output = Packet::new();
    for input in [&*particle_input, raster_input.as_deref().unwrap_or(&*particle_input)] {
        for (name, channel) in input.channels() {
            if matches!(name.as_str(), RASTER_CHANNEL | "RGBA" | composition_node_api::RASTER_INFO_CHANNEL | composition_node_api::DIRTY_CHANNEL | PARTICLES_CHANNEL) || output.channel(name).is_some() { continue; }
            output.insert(name.clone(), channel.clone())?;
        }
    }
    output.set_particles(Arc::new(system.clone()))?;
    output.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
    let info = if base.is_some() {
        raster_input.as_deref().and_then(Packet::raster_info).or_else(|| particle_input.raster_info()).cloned()
    } else { None }.unwrap_or(RasterInfo::new(RasterFormat::rgba32f(Some([request.canvas.0, request.canvas.1])), [request.canvas.0, request.canvas.1])?);
    output.set_raster_info(info)?;
    Ok(output)
}

pub fn evaluate(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    match &node.op {
        NodeOp::ParticleEmit { .. } => emit(node, request, upstream),
        NodeOp::ParticleSimulate { .. } => simulate(node, request, upstream),
        NodeOp::ParticleModify { .. } => modify(node, request, upstream),
        NodeOp::ParticleRender { .. } => render(node, request, upstream),
        _ => Err("not a particle operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{Graph, MergeOperation};
    use composition_node_api::OutputDescription;

    struct Probe(Arc<Packet>);
    impl UpstreamRequests for Probe {
        fn input(&self, _slot: usize, _request: RenderRequest) -> Result<Arc<Packet>, String> { Ok(Arc::clone(&self.0)) }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }

    fn request(frame: i32) -> RenderRequest { RenderRequest { frame, canvas: (64, 64), region: Region { x: 0, y: 0, width: 64, height: 64 } } }

    struct ModifyProbe { primary: Arc<Packet>, raster: Option<Arc<Packet>> }
    impl UpstreamRequests for ModifyProbe {
        fn input(&self, slot: usize, _request: RenderRequest) -> Result<Arc<Packet>, String> {
            match slot { 0 => Ok(Arc::clone(&self.primary)), 1 => self.raster.clone().ok_or("unexpected raster request".into()), _ => Err("unexpected input".into()) }
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }

    fn modifier_fixture() -> Particle {
        Particle { id: 1, name: "test".into(), position: [1.5, 2.5], velocity: [2.0, 4.0], acceleration: [1.0, 0.0], mass: 1.0, size: 2.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [0.5; 4] }
    }

    #[test]
    fn particle_modifier_operations_and_attributes() {
        use ParticleModifyOperation::*;
        for (op, expected) in [(Add, 10.0), (Subtract, 6.0), (Multiply, 16.0), (Divide, 4.0), (Replace, 2.0)] { assert_eq!(modify_value(8.0, 2.0, op), expected); }
        assert_eq!(modify_value(8.0, 0.0, Divide), 8.0);
        assert_eq!(modify_value(8.0, f32::NAN, Add), 8.0);
        let sample = [2.0, 3.0, 4.0, 0.5];
        let mut p = modifier_fixture();
        modify_particle(&mut p, ParticleAttribute::Position, sample, Replace);
        assert_eq!(p.position, [2.0, 3.0]);
        modify_particle(&mut p, ParticleAttribute::Velocity, sample, Replace);
        assert_eq!(p.velocity, [2.0, 3.0]);
        modify_particle(&mut p, ParticleAttribute::Acceleration, sample, Replace);
        assert_eq!(p.acceleration, [2.0, 3.0]);
        modify_particle(&mut p, ParticleAttribute::Color, sample, Replace);
        assert_eq!(p.color, sample);
        modify_particle(&mut p, ParticleAttribute::Mass, sample, Replace);
        assert_eq!(p.mass, 2.0);
        modify_particle(&mut p, ParticleAttribute::Mass, [-1.0; 4], Replace);
        assert_eq!(p.mass, 2.0);
        modify_particle(&mut p, ParticleAttribute::Size, sample, Add);
        assert_eq!(p.size, 4.0);
        modify_particle(&mut p, ParticleAttribute::Lifetime, sample, Multiply);
        assert_eq!(p.lifetime, 20.0);
        assert_eq!(sample_components([0.25, 0.5, 0.75, 1.0], ParticleSampleChannel::Green, 2.0), [1.0; 4]);
    }

    #[test]
    fn modifier_samples_transformed_raster_and_preserves_other_channels() {
        let mut state = Packet::new();
        let mut system = ParticleSystem::empty("Modify");
        system.transform[0][2] = 8.0;
        system.particles.push(modifier_fixture());
        let mut outside = modifier_fixture();
        outside.id = 2;
        outside.position = [-20.0, 2.5];
        system.particles.push(outside.clone());
        state.set_particles(Arc::new(system)).unwrap();
        state.insert("keep", Channel::Point([9.0, 7.0])).unwrap();
        let mut field = Packet::new();
        let area = Region { x: 0, y: 0, width: 4, height: 4 };
        let mut pixels = vec![Pixel::from_straight([0.0; 4]); 16];
        pixels[9] = Pixel::from_straight([0.25, 0.75, 0.0, 0.5]);
        field.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(area, pixels).unwrap())).unwrap();
        let mut matrix = composition_node_api::IDENTITY_MATRIX;
        matrix[0][2] = 8.0;
        field.set_channel_transform(RASTER_CHANNEL, matrix).unwrap();
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::ParticleModify { activate: true, attribute: ParticleAttribute::Velocity, channel: ParticleSampleChannel::Rgba, scale: 4.0, operation: ParticleModifyOperation::Add }, "Modify").unwrap();
        let primary = Arc::new(state);
        let result = evaluate(graph.node(id).unwrap(), request(1), &ModifyProbe { primary: Arc::clone(&primary), raster: Some(Arc::new(field)) }).unwrap();
        assert_eq!(result.particles().unwrap().particles[0].velocity, [3.0, 7.0]);
        assert_eq!(result.particles().unwrap().particles[1], outside);
        assert_eq!(result.point("keep"), Some([9.0, 7.0]));
        assert_eq!(primary.particles().unwrap().particles[0].velocity, [2.0, 4.0]);
        assert!(result.raster(RASTER_CHANNEL).is_err());
        let id = graph.add(NodeOp::ParticleModify { activate: false, attribute: ParticleAttribute::Mass, channel: ParticleSampleChannel::Red, scale: 1.0, operation: ParticleModifyOperation::Replace }, "Bypass").unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &ModifyProbe { primary: Arc::clone(&primary), raster: None }).unwrap();
        assert_eq!(result.particles(), primary.particles());
        assert!(result.channel(PARTICLES_CHANNEL).unwrap().same_data(primary.channel(PARTICLES_CHANNEL).unwrap()));
    }

    #[test]
    fn mass_changes_force_acceleration_without_scaling_direct_acceleration() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::ParticleSimulate { time_step: 1.0, substeps: 1, acceleration: [4.0, 0.0] }, "Simulate").unwrap();
        let mut system = ParticleSystem::empty("Mass");
        let mut light = modifier_fixture();
        light.velocity = [0.0; 2];
        let mut heavy = light.clone();
        heavy.id = 2;
        heavy.mass = 2.0;
        system.particles.extend([light, heavy]);
        let mut packet = Packet::new();
        packet.set_particles(Arc::new(system)).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &Probe(Arc::new(packet))).unwrap();
        let particles = &result.particles().unwrap().particles;
        assert_eq!(particles[0].velocity, [5.0, 0.0]);
        assert_eq!(particles[1].velocity, [3.0, 0.0]);
        assert_eq!(particles[1].acceleration, [1.0, 0.0]);
        assert_eq!(particles[1].mass, 2.0);
    }

    #[test]
    fn deterministic_point_emission_and_integration() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Test emitter").unwrap();
        let data = graph.add(NodeOp::ImageInput, "data").unwrap();
        graph.connect(data, emitter, 0).unwrap();
        let sim = graph.add(NodeOp::particle_simulate_default(), "Sim").unwrap();
        graph.connect(emitter, sim, 0).unwrap();
        let mut point = Packet::new();
        point.insert("points.target", Channel::Point([12.0, 15.0])).unwrap();
        let probe = Probe(Arc::new(point));
        let emit = graph.node(emitter).unwrap();
        let first = evaluate(emit, request(5), &probe).unwrap();
        let second = evaluate(emit, request(5), &probe).unwrap();
        assert_eq!(first.particles(), second.particles());
        assert_eq!(first.particles().unwrap().particles.len(), 16);
        assert!(first.particles().unwrap().particles.iter().all(|particle| particle.position == [12.0, 15.0]));
        let sim_packet = evaluate(graph.node(sim).unwrap(), request(5), &Probe(Arc::new(first))).unwrap();
        assert!(sim_packet.particles().unwrap().particles[0].age > 0.0);
        assert_ne!(sim_packet.particles().unwrap().particles[0].position, [12.0, 15.0]);
    }

    #[test]
    fn curve_normal_and_raster_weighted_emission() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, source_name, rate, .. } = &mut op { *source = ParticleEmitterSource::Curve; *source_name = "Path".into(); *rate = 32; }
        let curve_emitter = graph.add(op, "Curve emitter").unwrap();
        let data = graph.add(NodeOp::ImageInput, "curve data").unwrap();
        graph.connect(data, curve_emitter, 0).unwrap();
        let mut curve = PolyData::default();
        curve.name = "Path".into();
        curve.vertices = vec![composition_core::PolyVertex::new([10.0, 10.0]), composition_core::PolyVertex::new([20.0, 10.0])];
        curve.closed = false;
        let mut packet = Packet::new();
        packet.insert("curve", Channel::Curve(Arc::new(curve))).unwrap();
        let result = evaluate(graph.node(curve_emitter).unwrap(), request(9), &Probe(Arc::new(packet))).unwrap();
        assert_eq!(result.particles().unwrap().particles.len(), 32);
        assert!(result.particles().unwrap().particles.iter().all(|item| item.position[1] == 10.0));

        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, region, rate, density, .. } = &mut op { *source = ParticleEmitterSource::Raster; *region = [0, 0, 2, 2]; *rate = 8; *density = ParticleDensity::Alpha; }
        let raster_emitter = graph.add(op, "Raster emitter").unwrap();
        let raster_data = graph.add(NodeOp::ImageInput, "raster data").unwrap();
        graph.connect(raster_data, raster_emitter, 0).unwrap();
        let roi = Region { x: 0, y: 0, width: 2, height: 2 };
        let pixels = vec![Pixel { rgba: [0.0; 4] }, Pixel::from_straight([1.0, 1.0, 1.0, 1.0]), Pixel { rgba: [0.0; 4] }, Pixel { rgba: [0.0; 4] }];
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(roi, pixels).unwrap())).unwrap();
        let emitted = evaluate(graph.node(raster_emitter).unwrap(), request(9), &Probe(Arc::new(packet))).unwrap();
        assert_eq!(emitted.particles().unwrap().particles.len(), 8);
        assert!(emitted.particles().unwrap().particles.iter().all(|item| item.position[0] >= 1.0 && item.position[0] < 2.0 && item.position[1] < 1.0));
    }

    #[test]
    fn emitter_reuses_system_without_resetting_identity_or_transform() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { system_name, rate, .. } = &mut op { *system_name = "New System".into(); *rate = 800; }
        let emitter = graph.add(op, "Emitter").unwrap();
        let source = graph.add(NodeOp::Pull { source: "History".into(), offset: 1 }, "Previous frame").unwrap();
        graph.connect(source, emitter, 0).unwrap();
        let mut old = ParticleSystem::empty("Original");
        old.transform[0][2] = 37.0;
        old.particles.push(Particle { mass: 1.0, id: 99, name: "old".into(), position: [2.0, 3.0], velocity: [0.0; 2], acceleration: [0.0; 2], size: 2.0, age: 1.0, born: 2.0, lifetime: 100.0, color: [1.0; 4] });
        let mut packet = Packet::new();
        packet.set_particles(Arc::new(old.clone())).unwrap();
        let first = evaluate(graph.node(emitter).unwrap(), request(10), &Probe(Arc::new(packet.clone()))).unwrap();
        let second = evaluate(graph.node(emitter).unwrap(), request(10), &Probe(Arc::new(packet))).unwrap();
        let result = first.particles().unwrap();
        assert_eq!(result.particles.len(), 801);
        assert_eq!(result.name, "Original");
        assert_eq!(result.transform, old.transform);
        assert_eq!(result.particles[0], old.particles[0]);
        assert_eq!(first.particles(), second.particles());
        let mut new_graph = Graph::new();
        let mut fresh_op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { system_name, .. } = &mut fresh_op { *system_name = "Fresh".into(); }
        let fresh_id = new_graph.add(fresh_op, "Emitter").unwrap();
        let fresh = evaluate(new_graph.node(fresh_id).unwrap(), request(10), &Probe(Arc::new(Packet::new()))).unwrap();
        assert_eq!(fresh.particles().unwrap().name, "Fresh");

    }

    struct DualProbe(Arc<Packet>, Arc<Packet>);
    impl UpstreamRequests for DualProbe {
        fn input(&self, slot: usize, _request: RenderRequest) -> Result<Arc<Packet>, String> {
            Ok(Arc::clone(if slot == 0 { &self.0 } else { &self.1 }))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }

    #[test]
    fn feedback_particles_and_independent_geometry_are_both_consumed() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source_name, rate, .. } = &mut op { *source_name = "tip".into(); *rate = 1024; }
        let emitter = graph.add(op, "Emitter").unwrap();
        let history = graph.add(NodeOp::Pull { source: "Particles".into(), offset: 1 }, "Pull").unwrap();
        let geometry = graph.add(NodeOp::ImageInput, "Geometry").unwrap();
        graph.connect(history, emitter, 0).unwrap();
        graph.connect(geometry, emitter, 1).unwrap();
        let mut previous = ParticleSystem::empty("Persisted");
        previous.particles.push(Particle { mass: 1.0, id: 121, name: "keep".into(), position: [1.0, 2.0], velocity: [0.0; 2], acceleration: [0.0; 2], size: 1.0, age: 2.0, born: 1.0, lifetime: 50.0, color: [1.0; 4] });
        let mut state = Packet::new();
        state.set_particles(Arc::new(previous)).unwrap();
        let mut source = Packet::new();
        source.insert("points.tip", Channel::Point([31.0, 42.0])).unwrap();
        let result = evaluate(graph.node(emitter).unwrap(), request(12), &DualProbe(Arc::new(state), Arc::new(source))).unwrap();
        let system = result.particles().unwrap();
        assert_eq!(system.name, "Persisted");
        assert_eq!(system.particles.len(), 1025);
        assert_eq!(system.particles[0].name, "keep");
        assert!(system.particles[1..].iter().all(|particle| particle.position == [31.0, 42.0]));
    }

    #[test]
    fn parallel_simulation_is_the_same_as_independent_scalar_steps() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_simulate_default();
        if let NodeOp::ParticleSimulate { time_step, substeps, acceleration } = &mut op { *time_step = 2.0; *substeps = 4; *acceleration = [0.5, -0.25]; }
        let sim = graph.add(op, "Sim").unwrap();
        let mut system = ParticleSystem::empty("Scene");
        for id in 0..1024_u64 {
            system.particles.push(Particle { mass: 1.0, id, name: String::new(), position: [id as f32, 0.0], velocity: [1.0, 0.5], acceleration: [0.0; 2], size: 1.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] });
        }
        let mut state = Packet::new();
        state.set_particles(Arc::new(system)).unwrap();
        let updated = evaluate(graph.node(sim).unwrap(), request(12), &Probe(Arc::new(state))).unwrap();
        let system = updated.particles().unwrap();
        assert_eq!(system.particles.len(), 1024);
        assert_eq!(system.particles[0].velocity, [2.0, 0.0]);
        assert_eq!(system.particles[0].position, [3.25, 0.375]);
        assert_eq!(system.particles[0].age, 2.0);
    }

    #[test]
    fn renderer_parallel_equals_serial_with_overlap() {
        let mut particles = Vec::new();
        for i in 0..1_200_u64 {
            particles.push(Particle { mass: 1.0, id: i, name: String::new(), position: [(i % 87) as f32, (i % 143) as f32], velocity: [1.5, 2.5], acceleration: [0.0; 2], size: 2.0 + (i % 4) as f32, age: 0.0, born: 0.0, lifetime: 10.0, color: [0.8, 0.2, 0.3, 0.4] });
        }
        let region = Region { x: 0, y: 0, width: 128, height: 192 };
        let matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for mode in [ParticleRenderMode::Points, ParticleRenderMode::Circles, ParticleRenderMode::Streaks] {
            let serial = render_particles(&particles, matrix, region, mode, 1.0, 1.0, ParticleFalloff::default(), false).unwrap();
            let parallel = render_particles(&particles, matrix, region, mode, 1.0, 1.0, ParticleFalloff::default(), true).unwrap();
            assert_eq!(serial, parallel);
        }
    }

    #[test]
    fn lifetime_removal_and_render() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_simulate_default();
        if let NodeOp::ParticleSimulate { time_step, substeps, .. } = &mut op { *time_step = 2.0; *substeps = 4; }
        let sim = graph.add(op, "Sim").unwrap();
        let renderer = graph.add(NodeOp::particle_render_default(), "Render").unwrap();
        let mut system = ParticleSystem::empty("test");
        system.particles.push(Particle { mass: 1.0, id: 1, name: "p".into(), position: [8.0, 8.0], velocity: [1.0, 0.0], acceleration: [0.0, 0.0], size: 3.0, age: 0.0, born: 1.0, lifetime: 1.0, color: [1.0; 4] });
        let mut packet = Packet::new();
        packet.insert(PARTICLES_CHANNEL, Channel::Particles(Arc::new(system.clone()))).unwrap();
        let updated = evaluate(graph.node(sim).unwrap(), request(2), &Probe(Arc::new(packet))).unwrap();
        assert!(updated.particles().unwrap().particles.is_empty());
        system.particles[0].lifetime = 100.0;
        let mut packet = Packet::new();
        packet.insert(PARTICLES_CHANNEL, Channel::Particles(Arc::new(system))).unwrap();
        let rendered = evaluate(graph.node(renderer).unwrap(), request(2), &Probe(Arc::new(packet))).unwrap();
        assert!(rendered.raster(RASTER_CHANNEL).unwrap().pixels.iter().any(|pixel| pixel.rgba[3] > 0.0));
    }

    #[test]
    fn nurbs_curve_emits_along_evaluated_path_not_control_polygon() {
        let mut curve = PolyData::default();
        curve.name = "Rounded".into();
        let mut packet = Packet::new();
        packet.insert("curve", Channel::Curve(Arc::new(curve.clone()))).unwrap();
        let segments = curve_segments(&packet, "Rounded");
        assert!(segments.len() >= 128, "NURBS emitter must sample the actual spline");
        let path = curve.native_path([1.0; 4]).unwrap();
        let expected = path.evaluate(0.25).unwrap();
        assert!(segments.iter().any(|segment| (segment.a[0] - expected.x as f32).hypot(segment.a[1] - expected.y as f32) < 0.25));
        assert!(segments.iter().any(|segment| (segment.a[0] - curve.vertices[0].point[0]).abs() > 2.0 && (segment.a[1] - curve.vertices[0].point[1]).abs() > 2.0));
    }

    #[test]
    fn curve_birth_tint_interpolates_and_modulates_alpha() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, source_name, rate, color, .. } = &mut op {
            *source = ParticleEmitterSource::Curve;
            *source_name = "Tint".into();
            *rate = 48;
            *color = [0.5, 0.25, 1.0, 0.6];
        }
        let id = graph.add(op, "Emitter").unwrap();
        let source = graph.add(NodeOp::ImageInput, "Path").unwrap();
        graph.connect(source, id, 0).unwrap();
        let mut curve = PolyData::polygon([[0.0, 10.0], [20.0, 10.0]], false);
        curve.name = "Tint".into();
        curve.vertices[0].rgba = Some([1.0, 0.0, 0.0, 0.5]);
        curve.vertices[1].rgba = Some([0.0, 0.0, 1.0, 1.0]);
        let mut packet = Packet::new();
        packet.insert("curve", Channel::Curve(Arc::new(curve))).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(4), &Probe(Arc::new(packet))).unwrap();
        let system = result.particles().unwrap();
        assert_eq!(system.particles.len(), 48);
        let mut extremes = (f32::MAX, f32::MIN);
        for particle in &system.particles {
            let u = particle.position[0] / 20.0;
            extremes.0 = extremes.0.min(u);
            extremes.1 = extremes.1.max(u);
            assert!((particle.color[0] - 0.5 * (1.0 - u)).abs() < 0.0001);
            assert_eq!(particle.color[1], 0.0);
            assert!((particle.color[2] - u).abs() < 0.0001);
            assert!((particle.color[3] - (0.5 + 0.5 * u) * 0.6).abs() < 0.0001);
        }
        assert!(extremes.1 - extremes.0 > 0.5);
    }

    #[test]
    fn circle_falloff_and_velocity_stroke_are_centered_and_antialiased() {
        let particle = Particle { mass: 1.0, id: 1, name: String::new(), position: [10.0, 10.0], velocity: [8.0, 0.0], acceleration: [0.0; 2], size: 5.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] };
        let matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let area = Region { x: 0, y: 0, width: 20, height: 20 };
        let circles = render_particles(&[particle.clone()], matrix, area, ParticleRenderMode::Circles, 1.0, 1.0, ParticleFalloff { circle: 1.0, streak: 0.0, center: 0.5 }, false).unwrap();
        let alpha = |x: usize, y: usize| circles[y * 20 + x].rgba[3];
        assert!(alpha(10, 10) > alpha(13, 10));
        assert!(alpha(13, 10) > alpha(15, 10));
        let streaks = render_particles(&[particle], matrix, area, ParticleRenderMode::Streaks, 1.0, 1.0, ParticleFalloff { circle: 0.0, streak: 0.0, center: 0.5 }, false).unwrap();
        let alpha = |x: usize, y: usize| streaks[y * 20 + x].rgba[3];
        assert!(alpha(10, 10) > alpha(7, 10));
        assert!(alpha(10, 10) > alpha(13, 10));
        assert!((alpha(7, 10) - alpha(12, 10)).abs() < 0.26);
        let solid = render_particles(&[Particle { mass: 1.0, id: 2, name: String::new(), position: [10.5, 10.5], velocity: [8.0, 0.0], acceleration: [0.0; 2], size: 2.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] }], matrix, area, ParticleRenderMode::Streaks, 1.0, 1.0, ParticleFalloff { circle: 0.0, streak: 1.0, center: 0.5 }, false).unwrap();
        assert!(solid[10 * 20 + 10].rgba[3] > 0.99);
        assert!(solid[10 * 20 + 7].rgba[3] > 0.99);
        assert!(solid[9 * 20 + 10].rgba[3] > 0.0);
        assert!(solid[8 * 20 + 10].rgba[3] < solid[9 * 20 + 10].rgba[3]);
        let wide = render_particles(&[Particle { mass: 1.0, id: 2, name: String::new(), position: [10.5, 10.5], velocity: [8.0, 0.0], acceleration: [0.0; 2], size: 2.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] }], matrix, area, ParticleRenderMode::Streaks, 3.0, 1.0, ParticleFalloff { circle: 0.0, streak: 1.0, center: 0.5 }, false).unwrap();
        assert!(wide[8 * 20 + 10].rgba[3] > solid[8 * 20 + 10].rgba[3]);
    }

    #[test]
    fn velocity_stroke_peak_position_moves_segment_without_moving_particle() {
        let particle = Particle { mass: 1.0, id: 1, name: String::new(), position: [12.5, 10.5], velocity: [12.0, 0.0], acceleration: [0.0; 2], size: 2.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] };
        let matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for (peak, tail, head) in [(0.0, 12.5, 24.5), (0.25, 9.5, 21.5), (0.5, 6.5, 18.5), (0.75, 3.5, 15.5), (1.0, 0.5, 12.5)] {
            let projected = project_particle(&particle, matrix, ParticleRenderMode::Streaks, 1.0, 1.0, peak).unwrap();
            assert_eq!(projected.center, particle.position);
            assert!((projected.tail[0] - tail).abs() < 0.001, "tail at peak {peak}");
            assert!((projected.head[0] - head).abs() < 0.001, "head at peak {peak}");
            assert!((projected.head[0] - projected.tail[0] - 12.0).abs() < 0.001);
        }
    }

    #[test]
    fn velocity_stroke_falloff_tracks_configurable_peak() {
        let particle = Particle { mass: 1.0, id: 1, name: String::new(), position: [12.5, 10.5], velocity: [12.0, 0.0], acceleration: [0.0; 2], size: 2.0, age: 0.0, born: 0.0, lifetime: 10.0, color: [1.0; 4] };
        let matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let area = Region { x: 0, y: 0, width: 32, height: 20 };
        let raster = |peak, strength| render_particles(&[particle.clone()], matrix, area, ParticleRenderMode::Streaks, 1.0, 1.0, ParticleFalloff { circle: 0.0, streak: strength, center: peak }, false).unwrap();
        let alpha = |pixels: &[Pixel], x: usize| pixels[10 * 32 + x].rgba[3];
        let faded = raster(0.25, 0.0);
        assert!(alpha(&faded, 12) > 0.99, "peak remains opaque at particle");
        assert!(alpha(&faded, 11) > alpha(&faded, 10));
        assert!(alpha(&faded, 15) > alpha(&faded, 18));
        assert!((alpha(&faded, 11) - alpha(&faded, 15)).abs() < 0.03, "different distances must yield same normalized fade");
        assert!((alpha(&faded, 10) - alpha(&faded, 18)).abs() < 0.03);
        let flat = raster(0.25, 1.0);
        assert!((alpha(&flat, 11) - alpha(&flat, 18)).abs() < 0.03, "falloff=1 must keep uniform opacity");
        for peak in [0.0, 1.0] {
            let pixels = raster(peak, 0.0);
            assert!(pixels.iter().all(|pixel| pixel.rgba.iter().all(|value| value.is_finite())));
            assert!(alpha(&pixels, 12) > 0.99, "particle remains the peak at either endpoint");
        }
    }

    #[test]
    fn wide_velocity_strokes_match_between_serial_and_parallel_stripes() {
        let matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let region = Region { x: 10, y: 20, width: 128, height: 320 };
        let particles: Vec<Particle> = (0..640).map(|id| Particle { mass: 1.0,
            id,
            name: String::new(),
            position: [10.0 + (id % 95) as f32, 20.0 + (id % 290) as f32],
            velocity: [(id % 13) as f32 - 6.0, (id % 21) as f32 - 10.0],
            acceleration: [0.0; 2],
            size: 3.0,
            age: 0.0,
            born: 0.0,
            lifetime: 20.0,
            color: [0.8, 0.3, 0.2, 0.5],
        }).collect();
        let falloff = ParticleFalloff { circle: 0.0, streak: 0.25, center: 0.75 };
        let serial = render_particles(&particles, matrix, region, ParticleRenderMode::Streaks, 1.5, 2.0, falloff, false).unwrap();
        let parallel = render_particles(&particles, matrix, region, ParticleRenderMode::Streaks, 1.5, 2.0, falloff, true).unwrap();
        assert_eq!(serial, parallel);
    }

    #[test]
    fn inserting_nurbs_control_preserves_emitter_gradient() {
        let mut curve = PolyData::default();
        curve.closed = false;
        curve.vertices = [[4.0, 10.0], [16.0, 1.0], [32.0, 8.0], [48.0, 14.0]].into_iter().map(composition_core::PolyVertex::new).collect();
        for (index, vertex) in curve.vertices.iter_mut().enumerate() { vertex.rgba = Some([index as f32 / 3.0, 0.1, 1.0 - index as f32 / 3.0, 1.0]); }
        let mut before = Vec::new();
        poly_segments(&curve, &mut before);
        let path = curve.native_path([1.0; 4]).unwrap();
        let position = path.evaluate(0.4).unwrap();
        assert!(curve.insert_at([position.x as f32, position.y as f32], 0.25, [1.0; 4]).unwrap());
        let refined = curve.native_path([1.0; 4]).unwrap();
        for sample in 0..=80 {
            let u = f64::from(sample) / 80.0;
            let old_color = native_birth_color(&path, u, false).unwrap();
            let new_color = native_birth_color(&refined, u, false).unwrap();
            for component in 0..4 {
                assert!((old_color[component] - new_color[component]).abs() < 2.0e-5, "craft-nurbs color changed at u={u}, component {component}");
            }
        }
        let mut after = Vec::new();
        poly_segments(&curve, &mut after);
        for i in 1..19 {
            let fraction = i as f32 / 20.0;
            let a = &before[((before.len() - 1) as f32 * fraction).round() as usize];
            let b = &after[((after.len() - 1) as f32 * fraction).round() as usize];
            assert!((a.ca[0] - b.ca[0]).abs() < 0.03, "birth tint shifted after knot insertion");
            assert!((a.ca[2] - b.ca[2]).abs() < 0.03, "birth tint shifted after knot insertion");
        }
    }

    #[test]
    fn raster_birth_tint_uses_straight_linear_color_not_premultiplied_twice() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { source, region, rate, color, .. } = &mut op {
            *source = ParticleEmitterSource::Raster;
            *region = [0, 0, 1, 1];
            *rate = 8;
            *color = [0.5, 0.5, 0.25, 0.8];
        }
        let id = graph.add(op, "Emitter").unwrap();
        let raster = graph.add(NodeOp::ImageInput, "Raster").unwrap();
        graph.connect(raster, id, 0).unwrap();
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(Region { x: 0, y: 0, width: 1, height: 1 }, vec![Pixel::from_straight([0.8, 0.4, 0.2, 0.5])]).unwrap())).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &Probe(Arc::new(packet))).unwrap();
        assert_eq!(result.particles().unwrap().particles.len(), 8);
        for particle in &result.particles().unwrap().particles {
            for (got, expected) in particle.color.iter().zip([0.4, 0.2, 0.05, 0.4]) { assert!((*got - expected).abs() < 0.0001); }
        }
    }

    #[test]
    fn render_blends_with_input_raster_and_keeps_particles_editable() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { mode, operation, .. } = &mut op {
            *mode = ParticleRenderMode::Points;
            *operation = MergeOperation::Over;
        }
        let id = graph.add(op, "Render").unwrap();
        let mut system = ParticleSystem::empty("Live");
        let mut particle = Particle { mass: 1.0, id: 5, name: "Tint".into(), position: [8.0, 8.0], velocity: [0.0; 2], acceleration: [0.0; 2], size: 1.0, age: 0.0, born: 1.0, lifetime: 100.0, color: [0.0, 0.0, 1.0, 0.5] };
        // A previous simulation stage may edit any particle attribute.
        particle.size = 4.0;
        particle.color[2] = 1.0;
        system.particles.push(particle);
        let mut input = Packet::new();
        input.set_particles(Arc::new(system.clone())).unwrap();
        input.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request(1).region, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 64 * 64]).unwrap())).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &Probe(Arc::new(input))).unwrap();
        assert_eq!(result.particles(), Some(&system));
        let pixels = &result.raster(RASTER_CHANNEL).unwrap().pixels;
        assert_eq!(pixels[0].rgba, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(pixels[8 * 64 + 8].rgba, [0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn renderer_optional_second_input_and_old_graph_default_blend() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { mode, operation, .. } = &mut op {
            *mode = ParticleRenderMode::Points;
            *operation = MergeOperation::Behind;
        }
        let id = graph.add(op, "Render").unwrap();
        let particles_node = graph.add(NodeOp::ImageInput, "Particles").unwrap();
        let raster_node = graph.add(NodeOp::ImageInput, "Raster").unwrap();
        graph.connect(particles_node, id, 0).unwrap();
        graph.connect(raster_node, id, 1).unwrap();
        let mut particles = ParticleSystem::empty("Live");
        particles.particles.push(Particle { mass: 1.0, id: 7, name: "P".into(), position: [8.0, 8.0], velocity: [0.0; 2], acceleration: [0.0; 2], size: 2.0, age: 0.0, born: 1.0, lifetime: 100.0, color: [0.0, 0.0, 1.0, 0.5] });
        let mut state = Packet::new();
        state.set_particles(Arc::new(particles)).unwrap();
        let mut background = Packet::new();
        background.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request(1).region, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 64 * 64]).unwrap())).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &DualProbe(Arc::new(state), Arc::new(background))).unwrap();
        assert_eq!(result.raster(RASTER_CHANNEL).unwrap().pixels[8 * 64 + 8].rgba, [1.0, 0.0, 0.0, 1.0]);
        // Older saved graphs have no operation field and must continue to load.
        let mut json = serde_json::to_value(NodeOp::particle_render_default()).unwrap();
        json.as_object_mut().unwrap().remove("operation");
        let restored: NodeOp = serde_json::from_value(json).unwrap();
        assert!(matches!(restored, NodeOp::ParticleRender { operation: MergeOperation::Over, .. }));
    }


    #[test]
    fn particle_render_without_input_application_ignores_background_but_retains_particles() {
        let mut graph = Graph::new();
        let mut op = NodeOp::particle_render_default();
        if let NodeOp::ParticleRender { mode, apply_to_input, .. } = &mut op {
            *mode = ParticleRenderMode::Points;
            *apply_to_input = false;
        }
        let id = graph.add(op, "Independent particle source").unwrap();
        let mut system = ParticleSystem::empty("Live");
        system.particles.push(Particle { mass: 1.0, id: 9, name: "P".into(), position: [8.0, 8.0], velocity: [0.0; 2], acceleration: [0.0; 2], size: 1.0, age: 0.0, born: 1.0, lifetime: 100.0, color: [0.0, 1.0, 0.0, 1.0] });
        let mut input = Packet::new();
        input.set_particles(Arc::new(system.clone())).unwrap();
        input.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request(1).region, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 64 * 64]).unwrap())).unwrap();
        let result = evaluate(graph.node(id).unwrap(), request(1), &Probe(Arc::new(input))).unwrap();
        assert_eq!(result.particles(), Some(&system));
        assert_eq!(result.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.0; 4]);
        assert_eq!(result.raster(RASTER_CHANNEL).unwrap().pixels[8 * 64 + 8].rgba, [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn particle_stages_preserve_raster_and_metadata() {
        let mut graph = Graph::new();
        let upstream = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Particle Emit").unwrap();
        graph.connect(upstream, emitter, 0).unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Simulate").unwrap();
        graph.connect(emitter, simulate, 0).unwrap();
        let mut seed = Packet::new();
        let region = request(1).region;
        seed.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(region, vec![Pixel::from_straight([0.1, 0.2, 0.3, 1.0]); 64 * 64]).unwrap())).unwrap();
        seed.insert("marker", Channel::Static(serde_json::json!({"keep": true}))).unwrap();
        let emitted = evaluate(graph.node(emitter).unwrap(), request(1), &Probe(Arc::new(seed))).unwrap();
        assert!(emitted.particles().is_some());
        assert!(emitted.raster(RASTER_CHANNEL).is_ok());
        assert!(emitted.channel("marker").is_some());
        let simulated = evaluate(graph.node(simulate).unwrap(), request(1), &Probe(Arc::new(emitted))).unwrap();
        assert!(simulated.raster(RASTER_CHANNEL).is_ok());
        assert!(simulated.channel("marker").is_some());
        assert!(simulated.particles().is_some());
    }

}
