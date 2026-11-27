use composition_core::{CurveMode, GeneratorOptions, Node, NodeOp, Pixel, PolyData, Profile, RasterInfo, merge_pixel};
use composition_node_api::{Channel, ChannelContract, Packet, Raster, RasterFormat, RenderRequest, UpstreamRequests, CURVE_CHANNEL, CURVES_CHANNEL, RASTER_CHANNEL};
use craft_nurbs::{color::{Color, Paint, cms}, geom::{BezPath, PathData, Point, Rect, Shape}, region, sdf_meta};
use std::{collections::VecDeque, sync::{Arc, Mutex}};

const TOLERANCE: f64 = 0.025;
const CACHE_LIMIT: usize = 4;
const TRANSPARENT: Pixel = Pixel { rgba: [0.0; 4] };

fn closed_path(curve: &PolyData) -> Result<BezPath, String> {
    curve.validate()?;
    if !curve.closed || curve.vertices.len() < 3 { return Err(format!("{}: closed curve with at least three vertices required", curve.name)); }
    if curve.mode == CurveMode::Polygon {
        let mut path = BezPath::new();
        for (i, vertex) in curve.vertices.iter().enumerate() {
            let p = Point::new(vertex.point[0] as f64, vertex.point[1] as f64);
            if i == 0 { path.move_to(p); } else { path.line_to(p); }
        }
        path.close_path();
        Ok(path)
    } else { curve.native_path([0.0, 0.0, 0.0, 1.0])?.to_bezpath(TOLERANCE).map_err(|error| error.to_string()) }
}

fn single_curve(packet: &Packet, role: &str) -> Result<PolyData, String> {
    match packet.channel(CURVE_CHANNEL) {
        Some(Channel::Curve(curve)) => Ok(curve.as_ref().clone()),
        _ => Err(format!("{role} requires a single curve channel")),
    }
}

#[derive(Clone, PartialEq)]
struct RegionKey { outer: PolyData, inner: PolyData, profile: Profile }
struct PreparedRegion { field: region::Field, bounds: Rect }
static REGION_CACHE: Mutex<VecDeque<(RegionKey, Arc<PreparedRegion>)>> = Mutex::new(VecDeque::new());

fn cached<T: PartialEq, V>(storage: &Mutex<VecDeque<(T, Arc<V>)>>, key: T, prepare: impl FnOnce(&T) -> Result<V, String>) -> Result<Arc<V>, String> {
    {
        let mut cache = storage.lock().map_err(|_| "curve field cache poisoned")?;
        if let Some(i) = cache.iter().position(|entry| entry.0 == key) {
            let entry = cache.remove(i).expect("cache entry exists");
            let value = Arc::clone(&entry.1);
            cache.push_front(entry);
            return Ok(value);
        }
    }
    let value = Arc::new(prepare(&key)?);
    let mut cache = storage.lock().map_err(|_| "curve field cache poisoned")?;
    if let Some(i) = cache.iter().position(|entry| entry.0 == key) {
        let entry = cache.remove(i).expect("cache entry exists");
        let result = Arc::clone(&entry.1);
        cache.push_front(entry);
        return Ok(result);
    }
    cache.push_front((key, Arc::clone(&value)));
    cache.truncate(CACHE_LIMIT);
    Ok(value)
}

fn region_field(outer: PolyData, inner: PolyData, profile: Profile) -> Result<Arc<PreparedRegion>, String> {
    cached(&REGION_CACHE, RegionKey { outer, inner, profile }, |key| {
        let outer = closed_path(&key.outer)?;
        let inner = closed_path(&key.inner)?;
        let bounds = outer.bounding_box();
        let field = region::Field::new(&outer, &inner, key.profile.clone(), TOLERANCE)?;
        Ok(PreparedRegion { field, bounds })
    })
}

fn encode(value: f32) -> f32 {
    let v = value.clamp(0.0, 1.0);
    if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
fn decode(v: f32) -> f32 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }

#[derive(Clone, PartialEq)]
struct SdfKey { components: Vec<(PolyData, f64)>, radius: f64, threshold: f64, detail: u16, cms: cms::ColorSettings }
struct PreparedSdf { field: sdf_meta::Field, bounds: Option<Rect> }
static SDF_CACHE: Mutex<VecDeque<(SdfKey, Arc<PreparedSdf>)>> = Mutex::new(VecDeque::new());

fn sdf_field(components: Vec<(PolyData, f64)>, radius: f64, threshold: f64, detail: u16) -> Result<Arc<PreparedSdf>, String> {
    cached(&SDF_CACHE, SdfKey { components, radius, threshold, detail, cms: cms::active_settings() }, |key| {
        let mut paths = Vec::new();
        let mut bounds: Option<Rect> = None;
        for (curve, weight) in &key.components {
            if *weight == 0.0 { continue; }
            let path = sdf_meta::validate_path(PathData::from_bezpath(&closed_path(curve)?))?;
            let b = path.bounds().ok_or("empty SDF contour")?;
            if *weight > 0.0 { bounds = Some(bounds.map_or(b, |old| old.union(b))); }
            let rgba = curve.fill_rgba.unwrap_or([0.0; 4]);
            let rgb = cms::active().srgb_to_rgb([encode(rgba[0]), encode(rgba[1]), encode(rgba[2])]);
            let paint = if *weight > 0.0 { Paint::solid(Color::rgb(rgb[0], rgb[1], rgb[2])) } else { Paint::None };
            paths.push((path, paint, rgba[3], *weight));
        }
        let bounds = bounds.map(|b| b.inflate(key.radius * 1.01, key.radius * 1.01));
        let tolerance = bounds.map_or(TOLERANCE, |b| (b.width().max(b.height()) / f64::from(key.detail) * 0.1).max(0.001));
        let inputs = paths.into_iter().map(|(path, paint, opacity, weight)| sdf_meta::Input::new(&path, paint, opacity, weight, tolerance)).collect::<Result<Vec<_>, _>>()?;
        Ok(PreparedSdf { field: sdf_meta::Field { inputs, method: sdf_meta::Method::Pixar, radius: key.radius, threshold: key.threshold }, bounds })
    })
}

fn output_size(options: &GeneratorOptions, upstream: &dyn UpstreamRequests, inherit: bool) -> Result<[u32; 2], String> {
    if inherit {
        if let Some(description) = upstream.input_output_description(0)? {
            if let Some(size) = description.channels.into_iter().find_map(|channel| match channel.contract { ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions, _ => None }) { return Ok(size); }
        }
    }
    Ok([options.width, options.height])
}

fn background_at(input: Option<&Packet>, x: u32, y: u32) -> Pixel {
    let Some(input) = input else { return TRANSPARENT; };
    if let Some(b) = input.raster_info().and_then(|info| info.crop_bounds) { if x < b[0] || y < b[1] || x >= b[2] || y >= b[3] { return TRANSPARENT; } }
    let Ok(raster) = input.raster(RASTER_CHANNEL).or_else(|_| input.raster("RGBA")) else { return TRANSPARENT; };
    let r = raster.region;
    if x < r.x || y < r.y || x-r.x >= r.width || y-r.y >= r.height { return TRANSPARENT; }
    raster.pixels[(y-r.y) as usize * r.width as usize + (x-r.x) as usize]
}

fn rasterize(request: RenderRequest, size: [u32; 2], bounds: Option<Rect>, options: &GeneratorOptions, background: Option<&Packet>, sample: impl Fn(Point) -> Pixel) -> Result<Packet, String> {
    let request = RenderRequest { canvas: (size[0], size[1]), ..request };
    request.region.validate(request.canvas)?;
    let r = request.region;
    let count = (r.width as usize).checked_mul(r.height as usize).ok_or("curve field ROI too large")?;
    let mut pixels = Vec::with_capacity(count);
    let crop = background.and_then(|packet| packet.raster_info()).and_then(|info| info.crop_bounds);
    for y in r.y..r.y+r.height { for x in r.x..r.x+r.width {
        let mut result = TRANSPARENT;
        if bounds.is_some_and(|b| b.contains(Point::new(f64::from(x)+0.5, f64::from(y)+0.5))) {
            for dy in [0.25, 0.75] { for dx in [0.25, 0.75] {
                if options.use_crop && crop.is_some_and(|b| x < b[0] || y < b[1] || x >= b[2] || y >= b[3]) { continue; }
                let pixel = sample(Point::new(f64::from(x)+dx, f64::from(y)+dy));
                for (dst, src) in result.rgba.iter_mut().zip(pixel.rgba) { *dst += src * 0.25; }
            } }
        }
        if options.apply && background.is_some() { result = merge_pixel(result, background_at(background, x, y), options.operation, 1.0); }
        pixels.push(result);
    } }
    let mut packet = Packet::new();
    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(r, pixels)?))?;
    let mut info = RasterInfo::new(RasterFormat::rgba32f(Some(size)), size)?;
    info.ndc_bounds = background.and_then(|p| p.raster_info()).and_then(|i| i.ndc_bounds);
    let full = [0, 0, size[0], size[1]];
    let generated = bounds.map(|b| {
        let b = b.inflate(1.0, 1.0);
        [b.x0.floor().clamp(0.0, f64::from(size[0])) as u32, b.y0.floor().clamp(0.0, f64::from(size[1])) as u32, b.x1.ceil().clamp(0.0, f64::from(size[0])) as u32, b.y1.ceil().clamp(0.0, f64::from(size[1])) as u32]
    }).filter(|b| b[0] < b[2] && b[1] < b[3]);
    info.crop_bounds = if options.apply && background.is_some() {
        let base = crop.unwrap_or(full);
        Some(generated.map_or(base, |b| [base[0].min(b[0]), base[1].min(b[1]), base[2].max(b[2]), base[3].max(b[3])]))
    } else { generated }.filter(|b| *b != full);
    packet.set_raster_info(info)?;
    Ok(packet)
}

fn connected(node: &Node, slot: usize) -> bool { node.inputs.get(slot).copied().flatten().is_some() }

pub(crate) fn evaluate(node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    match &node.op {
        NodeOp::CurveRegion { rgba, feather, options } if output == 0 => {
            let size = output_size(options, upstream, true)?;
            let request = RenderRequest { canvas: (size[0], size[1]), ..request };
            let has_raster = connected(node, 0) && upstream.input_output_description(0)?.is_some_and(|d| d.channels.iter().any(|c| matches!(&c.contract, ChannelContract::Raster(_))));
            let background = if has_raster && (options.apply || options.use_crop) { Some(upstream.input(0, request)?) } else { None };
            let prepared = if connected(node, 0) && connected(node, 1) {
                let outer = if let Some(packet) = &background { single_curve(packet, "Region Outer")? } else { single_curve(upstream.input_curve_data(0, request)?.as_ref(), "Region Outer")? };
                let inner = single_curve(upstream.input_curve_data(1, request)?.as_ref(), "Region Inner")?;
                Some(region_field(outer, inner, feather.clone())?)
            } else { None };
            rasterize(request, size, prepared.as_ref().map(|p| p.bounds.inflate(1.0, 1.0)), options, background.as_deref(), |point| {
                let mut color = *rgba;
                color[3] *= prepared.as_ref().map_or(0.0, |p| p.field.alpha(point) as f32);
                Pixel::from_straight(color)
            })
        }
        NodeOp::SdfMeta { inputs, weights, radius, threshold, detail, options } if output < 2 => {
            if weights.len() != *inputs { return Err("SDF Meta input count and weight count differ".into()); }
            let mut components = Vec::new();
            for (slot, weight) in weights.iter().copied().enumerate() {
                if !connected(node, slot) { continue; }
                let packet = upstream.input_curve_data(slot, request)?;
                if let Some(Channel::Curve(curve)) = packet.channel(CURVE_CHANNEL) { components.push((curve.as_ref().clone(), weight)); }
                else if let Some(Channel::Curves(curves)) = packet.channel(CURVES_CHANNEL) { components.extend(curves.iter().cloned().map(|c| (c, weight))); }
                else { return Err(format!("SDF Meta input {} has no curve or curve array", slot + 1)); }
                if components.len() > sdf_meta::MAX_COMPONENTS { return Err("SDF Meta supports at most 64 curves including arrays".into()); }
            }
            if output == 1 {
                let mut packet = Packet::new();
                packet.insert(CURVES_CHANNEL, Channel::Curves(Arc::new(components.into_iter().map(|(curve, _)| curve).collect())))?;
                return Ok(packet);
            }
            let prepared = sdf_field(components, *radius, *threshold, *detail)?;
            let size = output_size(options, upstream, false)?;
            rasterize(request, size, prepared.bounds, options, None, |p| {
                if prepared.field.value(p) < prepared.field.threshold { return TRANSPARENT; }
                let (color, alpha) = prepared.field.color(p);
                let [r, g, b] = color.to_rgb().map(decode);
                Pixel::from_straight([r, g, b, alpha])
            })
        }
        _ => Err(format!("invalid curve field node output {output}")),
    }
}
