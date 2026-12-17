use composition_core::{merge_pixel, MergeOperation, Pixel, PolyData, StrokeJoin, StrokeCap};
use composition_node_api::{Raster, Region};
mod texture_mapping { include!("texture_mapping.rs"); }
use std::{collections::VecDeque, sync::{Arc, Mutex}};
use craft_nurbs::SamplingOptions;
use craft_nurbs::{LineJoin, LineCap, color::{Color, Paint}, geom::{Affine, Shape}, model::{Appearance, Curve, StrokeStyle}, prepare::{PreparedCurve, PreparedStroke}, raster::{self, Request}};

const TILE: u32 = 512;
const TOLERANCE: f64 = 0.025;
const STEPS: usize = 64;

fn decode_srgb(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub(crate) fn linear_pixel(bytes: &[u8]) -> Pixel {
    let alpha = bytes[3] as f32 / 255.0;
    if alpha == 0.0 { return Pixel { rgba: [0.0; 4] }; }
    Pixel { rgba: [decode_srgb(bytes[0] as f32 / 255.0 / alpha) * alpha, decode_srgb(bytes[1] as f32 / 255.0 / alpha) * alpha, decode_srgb(bytes[2] as f32 / 255.0 / alpha) * alpha, alpha] }
}

pub(super) fn rasterize_prepared(prepared: &PreparedCurve, request: Request, even_odd_fill: bool) -> Result<raster::Raster, String> {
    if !even_odd_fill { return prepared.rasterize(request); }
    if !prepared.visible { return raster::transparent(request); }
    let mut target = raster::rasterize_fill_parallel(&prepared.outline, request, true, raster::paint_sampler(&prepared.fill, prepared.outline.bounding_box())?)?;
    if let Some(stroke) = &prepared.stroke {
        let layer = match stroke {
            PreparedStroke::Plain { outline, paint } => raster::rasterize_fill_parallel(outline, request, false, raster::paint_sampler(paint, outline.bounding_box())?)?,
            PreparedStroke::Colored(strip) => raster::rasterize_quads(&strip.outline, &strip.quads, request, 1.0, true, false)?,
        };
        raster::over(&mut target, &layer)?;
    }
    for value in &mut target.pixels { *value = (f32::from(*value) * prepared.opacity).round() as u8; }
    Ok(target)
}

fn mask_pixel(color: [f32; 4], alpha: u8) -> Pixel {
    let mut rgba = color;
    rgba[3] *= alpha as f32 / 255.0;
    Pixel::from_straight(rgba)
}

#[derive(Clone, PartialEq)]
struct PreparationKey {
    view: Affine,
    curve: PolyData,
    fill: [f32; 4],
    stroke: [f32; 4],
    stroke_width: f32,
    join: StrokeJoin,
    cap: StrokeCap,
    quality: Option<[f64; 2]>,
    cms: craft_nurbs::color::cms::ColorSettings,
}

struct PreparedPair {
    even_odd_fill: bool,
    fill: Option<PreparedCurve>,
    stroke: Option<PreparedCurve>,
    texture_map: Mutex<Option<Arc<texture_mapping::CurveTextureMap>>>,
}

const PREPARED_CACHE_LIMIT: usize = 8;
type PreparedCache = Mutex<VecDeque<(PreparationKey, Arc<PreparedPair>)>>;
static PREPARED_CACHE: PreparedCache = Mutex::new(VecDeque::new());

fn prepare(key: &PreparationKey) -> Result<PreparedPair, String> {
    let PreparationKey { view, curve, fill, stroke, stroke_width, join, cap, quality, .. } = key;
    let (fill, stroke, stroke_width, join, cap, quality) = (*fill, *stroke, *stroke_width, *join, *cap, *quality);
    let colored = curve.colored.is_some();
    let draw_fill = curve.closed && curve.vertices.len() > 2 && fill[3] > 0.0;
    let draw_stroke = stroke_width > 0.0 && (stroke[3] > 0.0 || colored && curve.vertices.iter().any(|vertex| vertex.rgba.is_some_and(|rgba| rgba[3] > 0.0)));
    let path = curve.native_path(stroke)?;
    let even_odd_fill = path.has_closed_pastes();
    let mut stroke_style = StrokeStyle::new(Paint::solid(Color::WHITE), stroke_width as _);
    stroke_style.join = match join { StrokeJoin::Miter => LineJoin::Miter, StrokeJoin::Round => LineJoin::Round, StrokeJoin::Bevel => LineJoin::Bevel };
    stroke_style.cap = match cap { StrokeCap::Butt => LineCap::Butt, StrokeCap::Round => LineCap::Round, StrokeCap::Square => LineCap::Square };
    stroke_style.miter_limit = 4.0;
    let fill_curve = Curve { path: path.clone(), xf: *view, appearance: Appearance { fill: Paint::solid(Color::WHITE), stroke: StrokeStyle::new(Paint::None, 0.0) }, colored: None, opacity: 1.0, visible: true };
    let stroke_curve = Curve { path, xf: *view, appearance: Appearance { fill: Paint::None, stroke: stroke_style }, colored: curve.colored.clone(), opacity: 1.0, visible: true };
    let fill_prepared = if draw_fill { Some(PreparedCurve::new(&fill_curve, TOLERANCE as _, STEPS as _).map_err(|error| error.to_string())?) } else { None };
    let stroke_prepared = if draw_stroke {
        Some(match (curve.colored.is_some(), quality) {
            (true, Some([max_segment_length_px, max_deviation_px])) => PreparedCurve::new_with_sampling(&stroke_curve, TOLERANCE, Affine::IDENTITY, SamplingOptions { max_segment_length_px, max_deviation_px })?,
            _ => PreparedCurve::new(&stroke_curve, TOLERANCE, STEPS)?,
        })
    } else { None };
    Ok(PreparedPair { even_odd_fill, fill: fill_prepared, stroke: stroke_prepared, texture_map: Mutex::new(None) })
}

fn cached_prepare(storage: &PreparedCache, key: PreparationKey) -> Result<Arc<PreparedPair>, String> {
    let mut cache = storage.lock().map_err(|_| "PolyCurve prepared cache poisoned")?;
    if let Some(index) = cache.iter().position(|(stored, _)| stored == &key) {
        let entry = cache.remove(index).expect("cache index is valid");
        let prepared = Arc::clone(&entry.1);
        cache.push_back(entry);
        return Ok(prepared);
    }
    let prepared = Arc::new(prepare(&key)?);
    if cache.len() >= PREPARED_CACHE_LIMIT { cache.pop_front(); }
    cache.push_back((key, Arc::clone(&prepared)));
    Ok(prepared)
}

#[cfg(test)]
pub(crate) fn render(curve: &PolyData, fill: [f32; 4], stroke: [f32; 4], stroke_width: f32, join: StrokeJoin, cap: StrokeCap, quality: Option<[f64; 2]>, region: Region, texture: Option<&Raster>) -> Result<Vec<Pixel>, String> {
    render_transformed(curve,fill,stroke,stroke_width,join,cap,quality,region,texture,Affine::IDENTITY)
}

pub(crate) fn render_transformed(curve: &PolyData, fill: [f32; 4], stroke: [f32; 4], stroke_width: f32, join: StrokeJoin, cap: StrokeCap, quality: Option<[f64; 2]>, region: Region, texture: Option<&Raster>, view:Affine) -> Result<Vec<Pixel>, String> {
    let count = (region.width as usize).checked_mul(region.height as usize).ok_or("PolyCurve ROI too large")?;
    let mut pixels = vec![Pixel { rgba: [0.0; 4] }; count];
    let colored = curve.colored.is_some();
    let draw_fill = curve.closed && curve.vertices.len() > 2 && fill[3] > 0.0;
    let draw_stroke = stroke_width > 0.0 && (stroke[3] > 0.0 || colored && curve.vertices.iter().any(|vertex| vertex.rgba.is_some_and(|rgba| rgba[3] > 0.0)));
    if !draw_fill && !draw_stroke { return Ok(pixels); }
    let prepared = cached_prepare(&PREPARED_CACHE, PreparationKey { view, curve: curve.clone(), fill, stroke, stroke_width, join, cap, quality: if colored { quality } else { None }, cms: craft_nurbs::color::cms::active_settings() })?;
    let fill_prepared = &prepared.fill;
    let stroke_prepared = &prepared.stroke;
    let texture_map = if colored && stroke_prepared.is_some() && texture.is_some() {
        let mut cache = prepared.texture_map.lock().map_err(|_| "PolyCurve texture map cache poisoned")?;
        if cache.is_none() { *cache = Some(Arc::new(texture_mapping::CurveTextureMap::new(curve, stroke, stroke_width)?)); }
        cache.clone()
    } else { None };
    for oy in (0..region.height).step_by(TILE as usize) {
        for ox in (0..region.width).step_by(TILE as usize) {
            let width = TILE.min(region.width - ox);
            let height = TILE.min(region.height - oy);
            let request = || Request { view: Affine::IDENTITY, x: (region.x + ox) as i32, y: (region.y + oy) as i32, width, height, threads: 1 };
            let fill_image = fill_prepared.as_ref().map(|fill| rasterize_prepared(fill, request(), prepared.even_odd_fill)).transpose().map_err(|error| error.to_string())?;
            let stroke_image = stroke_prepared.as_ref().map(|prepared| prepared.rasterize(request())).transpose().map_err(|error| error.to_string())?;
            let expected = width as usize * height as usize * 4;
            if fill_image.as_ref().is_some_and(|image| image.pixels.len() != expected) || stroke_image.as_ref().is_some_and(|image| image.pixels.len() != expected) { return Err("Craft NURBS returned an invalid raster size".into()); }
            for y in 0..height {
                for x in 0..width {
                    let source = (y as usize * width as usize + x as usize) * 4;
                    let target = (oy + y) as usize * region.width as usize + (ox + x) as usize;
                    let base = fill_image.as_ref().map_or(Pixel { rgba: [0.0; 4] }, |image| mask_pixel(fill, image.pixels[source + 3]));
                    let outline = stroke_image.as_ref().map_or(Pixel { rgba: [0.0; 4] }, |image| if colored { linear_pixel(&image.pixels[source..source + 4]) } else { mask_pixel(stroke, image.pixels[source + 3]) });
                    let outline = match (texture_map.as_ref(), texture) {
                        (Some(mapping), Some(texture)) if outline.rgba[3] > 0.0 => {
                            let texel = mapping.sample([region.x as f32 + ox as f32 + x as f32 + 0.5, region.y as f32 + oy as f32 + y as f32 + 0.5], texture);
                            // Both source pixels are premultiplied linear RGBA.
                            // Multiply color AND alpha; multiplying only by outline alpha loses the vertex tint.
                            Pixel { rgba: std::array::from_fn(|channel| texel.rgba[channel] * outline.rgba[channel]) }
                        }
                        _ => outline,
                    };
                    pixels[target] = merge_pixel(outline, base, MergeOperation::Over, 1.0);
                }
            }
        }
    }
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{CurveMode, PolyVertex};

    fn example_curve() -> PolyData {
        PolyData { vertices: [[4.0, 24.0], [12.0, 2.0], [22.0, 2.0], [28.0, 24.0]].into_iter().map(PolyVertex::new).collect(), closed: false, mode: CurveMode::Nurbs, ..PolyData::default() }
    }

    #[test]
    fn colored_curve_texture_respects_source_alpha_and_roi() {
        let mut curve = PolyData { vertices: vec![PolyVertex::new([20.0, 20.0]), PolyVertex::new([75.0, 20.0])], mode: CurveMode::Nurbs, closed: false, ..PolyData::default() };
        curve.colored = Some(Default::default());
        let image = Raster::new(Region { x: 0, y: 0, width: 2, height: 2 }, vec![
            Pixel::from_straight([1.0, 0.0, 0.0, 1.0]), Pixel::from_straight([0.0, 0.0, 1.0, 0.25]),
            Pixel::from_straight([1.0, 0.0, 0.0, 1.0]), Pixel::from_straight([0.0, 0.0, 1.0, 0.25]),
        ]).unwrap();
        let draw = |curve: &PolyData, roi, texture| render(curve, [0.0; 4], [1.0; 4], 12.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), roi, texture).unwrap();
        let full_region = Region { x: 0, y: 0, width: 96, height: 48 };
        let plain = draw(&curve, full_region, None);
        let full = draw(&curve, full_region, Some(&image));
        let left = full[20 * 96 + 30];
        let right = full[20 * 96 + 64];
        assert!(left.rgba[0] > left.rgba[2]);
        assert!(right.rgba[2] > right.rgba[0]);
        assert!(right.rgba[3] < plain[20 * 96 + 64].rgba[3]);
        let partial = draw(&curve, Region { x: 18, y: 15, width: 64, height: 15 }, Some(&image));
        for y in 0..15 { for x in 0..64 { for c in 0..4 {
            assert!((partial[y * 64 + x].rgba[c] - full[(y + 15) * 96 + x + 18].rgba[c]).abs() < 0.02);
        } } }
        curve.colored = None;
        let uncolored = draw(&curve, full_region, Some(&image));
        let default = draw(&curve, full_region, None);
        assert_eq!(uncolored, default);
    }

    #[test]
    fn connected_texture_keeps_colored_vertex_tint() {
        let mut curve = PolyData { vertices: vec![PolyVertex::new([20.0, 20.0]), PolyVertex::new([75.0, 20.0])], mode: CurveMode::Nurbs, closed: false, ..PolyData::default() };
        curve.colored = Some(Default::default());
        for vertex in &mut curve.vertices { vertex.rgba = Some([1.0, 0.25, 0.0, 1.0]); }
        let image = Raster::new(Region { x: 0, y: 0, width: 2, height: 1 }, vec![Pixel::from_straight([1.0; 4]); 2]).unwrap();
        let roi = Region { x: 0, y: 0, width: 96, height: 48 };
        let plain = render(&curve, [0.0; 4], [1.0; 4], 12.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), roi, None).unwrap();
        let textured = render(&curve, [0.0; 4], [1.0; 4], 12.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), roi, Some(&image)).unwrap();
        let center = 20 * 96 + 45;
        assert!(plain[center].rgba[3] > 0.5);
        assert!(textured[center].rgba[0] > 2.0 * textured[center].rgba[1]);
        assert!(textured[center].rgba[2] < 0.05);
        assert!((textured[center].rgba[3] - plain[center].rgba[3]).abs() < 0.02);
    }

    #[test]
    fn native_curve_is_not_the_control_polygon_and_weights_change_it() {
        let mut curve = example_curve();
        let roi = Region { x: 0, y: 0, width: 32, height: 32 };
        let draw = |curve: &PolyData| render(curve, [0.0; 4], [1.0; 4], 2.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), roi, None).unwrap();
        let smooth = draw(&curve);
        assert!(smooth.iter().any(|p| p.rgba[3] > 0.5));
        curve.mode = CurveMode::Polygon;
        assert_ne!(draw(&curve), smooth);
        curve.mode = CurveMode::Nurbs;
        curve.vertices[1].weight = 8.0;
        assert_ne!(draw(&curve), smooth);
        curve.vertices[1].weight = 1.0;
        curve.vertices[1].corner = true;
        assert_ne!(draw(&curve), smooth);
    }

    #[test]
    fn native_colored_stroke_uses_control_colors_and_global_roi() {
        let mut curve = example_curve();
        curve.colored = Some(composition_core::ColorStroke::default());
        for vertex in &mut curve.vertices { vertex.rgba = Some([1.0, 0.0, 0.0, 0.5]); }
        let full = render(&curve, [0.0; 4], [0.0, 0.0, 0.0, 1.0], 4.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), Region { x: 0, y: 0, width: 32, height: 32 }, None).unwrap();
        assert!(full.iter().any(|p| p.rgba[0] > 0.35 && p.rgba[1] < 0.01 && p.rgba[3] > 0.35));
        let sub = render(&curve, [0.0; 4], [0.0, 0.0, 0.0, 1.0], 4.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), Region { x: 8, y: 5, width: 16, height: 18 }, None).unwrap();
        for y in 0..18 { for x in 0..16 { for channel in 0..4 { assert!((sub[y * 16 + x].rgba[channel] - full[(y + 5) * 32 + x + 8].rgba[channel]).abs() <= 0.02); } } }
    }

    #[test]
    fn closed_curve_fills_and_open_curve_does_not() {
        let mut curve = PolyData { vertices: [[4.0, 4.0], [28.0, 4.0], [28.0, 28.0], [4.0, 28.0]].into_iter().map(PolyVertex::new).collect(), closed: true, mode: CurveMode::Nurbs, ..PolyData::default() };
        let region = Region { x: 0, y: 0, width: 32, height: 32 };
        let draw = |curve: &PolyData| render(curve, [2.0, 0.5, 0.25, 0.5], [0.0; 4], 0.0, StrokeJoin::Round, StrokeCap::Butt, Some([2.0, 0.25]), region, None).unwrap();
        assert_eq!(draw(&curve)[16 * 32 + 16].rgba, [1.0, 0.25, 0.125, 0.5]);
        curve.closed = false;
        assert!(draw(&curve).iter().all(|p| p.rgba == [0.0; 4]));
    }

    #[test]
    fn native_plain_and_colored_strokes_honor_caps() {
        let mut curve = PolyData { vertices: [[20.0, 20.0], [60.0, 20.0]].into_iter().map(PolyVertex::new).collect(), closed: false, mode: CurveMode::Nurbs, ..PolyData::default() };
        let roi = Region { x: 0, y: 0, width: 80, height: 40 };
        for colored in [false, true] {
            curve.colored = colored.then(composition_core::ColorStroke::default);
            for cap in [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square] {
                let pixels = render(&curve, [0.0; 4], [1.0; 4], 20.0, StrokeJoin::Round, cap, Some([2.0, 0.25]), roi, None).unwrap();
                let alpha = |x: usize, y: usize| pixels[y * 80 + x].rgba[3];
                assert_eq!(alpha(11, 20) > 0.5, cap != StrokeCap::Butt);
                assert_eq!(alpha(11, 11) > 0.5, cap == StrokeCap::Square);
                assert_eq!(alpha(68, 20) > 0.5, cap != StrokeCap::Butt);
                assert!(alpha(40, 20) > 0.5);
            }
        }
    }

    #[test]
    fn adaptive_quality_reuses_prepared_geometry_and_changes_strip_density() {
        use craft_nurbs::prepare::PreparedStroke;
        let mut curve = example_curve();
        curve.colored = Some(composition_core::ColorStroke::default());
        for vertex in &mut curve.vertices { vertex.point[0] *= 20.0; vertex.point[1] *= 20.0; }
        curve.vertices[1].weight = 5.0;
        let mut key = PreparationKey { view:Affine::IDENTITY, curve, fill: [0.0; 4], stroke: [1.0; 4], stroke_width: 12.0, join: StrokeJoin::Round, cap: StrokeCap::Butt, quality: Some([2.0, 0.25]), cms: craft_nurbs::color::cms::active_settings() };
        let cache = Mutex::new(VecDeque::new());
        let fine = cached_prepare(&cache, key.clone()).unwrap();
        assert!(Arc::ptr_eq(&fine, &cached_prepare(&cache, key.clone()).unwrap()));
        key.quality = Some([8.0, 0.25]);
        let coarse = cached_prepare(&cache, key.clone()).unwrap();
        assert!(!Arc::ptr_eq(&fine, &coarse));
        let count = |p: &PreparedPair| match p.stroke.as_ref().unwrap().stroke.as_ref().unwrap() { PreparedStroke::Colored(strip) => strip.quads.len(), _ => panic!("expected colored strip") };
        assert!(count(&fine) > count(&coarse));
        key.curve.vertices[1].weight = 2.0;
        assert!(!Arc::ptr_eq(&coarse, &cached_prepare(&cache, key.clone()).unwrap()));
        key.quality = None;
        assert!(count(&cached_prepare(&cache, key.clone()).unwrap()) > 0);
        key.quality = Some([0.0, 0.25]);
        assert!(cached_prepare(&cache, key).is_err());
    }

    #[test]
    fn adaptive_colored_scanline_matches_global_frame() {
        let mut curve = example_curve();
        curve.colored = Some(composition_core::ColorStroke::default());
        curve.vertices[1].weight = 7.0;
        curve.vertices[1].rgba = Some([1.0, 0.25, 0.0, 0.8]);
        for vertex in &mut curve.vertices { vertex.point[0] *= 3.0; vertex.point[1] *= 3.0; }
        for quality in [Some([1.0, 0.25]), Some([4.0, 0.25]), None] {
            let draw = |region| render(&curve, [0.0; 4], [0.0, 0.0, 1.0, 1.0], 9.0, StrokeJoin::Round, StrokeCap::Round, quality, region, None).unwrap();
            let full = draw(Region { x: 0, y: 0, width: 96, height: 96 });
            assert!(full.iter().any(|pixel| pixel.rgba[3] > 0.25));
            for y in [7, 19, 35, 61, 80] {
                let row = draw(Region { x: 5, y, width: 85, height: 1 });
                for (actual, expected) in row.iter().zip(&full[(y as usize * 96 + 5)..(y as usize * 96 + 90)]) {
                    for channel in 0..4 { assert!((actual.rgba[channel] - expected.rgba[channel]).abs() <= 0.02); }
                }
            }
        }
    }

    #[test]
    fn coverage_mask_preserves_linear_hdr_and_alpha() {
        assert_eq!(mask_pixel([4.0, 2.0, 0.0, 0.5], 255).rgba, [2.0, 1.0, 0.0, 0.5]);
        assert_eq!(linear_pixel(&[0, 0, 0, 0]).rgba, [0.0; 4]);
        let pixel = linear_pixel(&[128, 0, 0, 128]);
        assert!((pixel.rgba[0] - 128.0 / 255.0).abs() < 1e-6);
    }
}
