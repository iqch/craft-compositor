use composition_core::{merge_pixel, MergeOperation, Pixel, PolyData, StrokeJoin, StrokeCap};
use composition_node_api::Region;
use craft_nurbs::{LineJoin, LineCap, color::{Color, Paint}, geom::Affine, model::{Appearance, Curve, StrokeStyle}, prepare::PreparedCurve, raster::Request};

const TILE: u32 = 512;
const TOLERANCE: f64 = 0.025;
const STEPS: usize = 64;

fn decode_srgb(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn linear_pixel(bytes: &[u8]) -> Pixel {
    let alpha = bytes[3] as f32 / 255.0;
    if alpha == 0.0 { return Pixel { rgba: [0.0; 4] }; }
    Pixel { rgba: [decode_srgb(bytes[0] as f32 / 255.0 / alpha) * alpha, decode_srgb(bytes[1] as f32 / 255.0 / alpha) * alpha, decode_srgb(bytes[2] as f32 / 255.0 / alpha) * alpha, alpha] }
}

fn mask_pixel(color: [f32; 4], alpha: u8) -> Pixel {
    let mut rgba = color;
    rgba[3] *= alpha as f32 / 255.0;
    Pixel::from_straight(rgba)
}

pub(crate) fn render(curve: &PolyData, fill: [f32; 4], stroke: [f32; 4], stroke_width: f32, join: StrokeJoin, cap: StrokeCap, region: Region) -> Result<Vec<Pixel>, String> {
    let count = (region.width as usize).checked_mul(region.height as usize).ok_or("PolyCurve ROI too large")?;
    let mut pixels = vec![Pixel { rgba: [0.0; 4] }; count];
    let colored = curve.colored.is_some();
    let draw_fill = curve.closed && curve.vertices.len() > 2 && fill[3] > 0.0;
    let draw_stroke = stroke_width > 0.0 && (stroke[3] > 0.0 || colored && curve.vertices.iter().any(|vertex| vertex.rgba.is_some_and(|rgba| rgba[3] > 0.0)));
    if !draw_fill && !draw_stroke { return Ok(pixels); }
    let path = curve.native_path(stroke)?;
    let mut stroke_style = StrokeStyle::new(Paint::solid(Color::WHITE), stroke_width as _);
    stroke_style.join = match join { StrokeJoin::Miter => LineJoin::Miter, StrokeJoin::Round => LineJoin::Round, StrokeJoin::Bevel => LineJoin::Bevel };
    stroke_style.cap = match cap { StrokeCap::Butt => LineCap::Butt, StrokeCap::Round => LineCap::Round, StrokeCap::Square => LineCap::Square };
    stroke_style.miter_limit = 4.0;
    let fill_curve = Curve { path: path.clone(), xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::solid(Color::WHITE), stroke: StrokeStyle::new(Paint::None, 0.0) }, colored: None, opacity: 1.0, visible: true };
    let stroke_curve = Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: stroke_style }, colored: curve.colored.clone(), opacity: 1.0, visible: true };
    let fill_prepared = if draw_fill { Some(PreparedCurve::new(&fill_curve, TOLERANCE as _, STEPS as _).map_err(|error| error.to_string())?) } else { None };
    let stroke_prepared = if draw_stroke { Some(PreparedCurve::new(&stroke_curve, TOLERANCE as _, STEPS as _).map_err(|error| error.to_string())?) } else { None };
    for oy in (0..region.height).step_by(TILE as usize) {
        for ox in (0..region.width).step_by(TILE as usize) {
            let width = TILE.min(region.width - ox);
            let height = TILE.min(region.height - oy);
            let request = || Request { view: Affine::IDENTITY, x: (region.x + ox) as i32, y: (region.y + oy) as i32, width, height, threads: 1 };
            let fill_image = fill_prepared.as_ref().map(|prepared| prepared.rasterize(request())).transpose().map_err(|error| error.to_string())?;
            let stroke_image = stroke_prepared.as_ref().map(|prepared| prepared.rasterize(request())).transpose().map_err(|error| error.to_string())?;
            let expected = width as usize * height as usize * 4;
            if fill_image.as_ref().is_some_and(|image| image.pixels.len() != expected) || stroke_image.as_ref().is_some_and(|image| image.pixels.len() != expected) { return Err("Craft NURBS returned an invalid raster size".into()); }
            for y in 0..height {
                for x in 0..width {
                    let source = (y as usize * width as usize + x as usize) * 4;
                    let target = (oy + y) as usize * region.width as usize + (ox + x) as usize;
                    let base = fill_image.as_ref().map_or(Pixel { rgba: [0.0; 4] }, |image| mask_pixel(fill, image.pixels[source + 3]));
                    let outline = stroke_image.as_ref().map_or(Pixel { rgba: [0.0; 4] }, |image| if colored { linear_pixel(&image.pixels[source..source + 4]) } else { mask_pixel(stroke, image.pixels[source + 3]) });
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
    fn native_curve_is_not_the_control_polygon_and_weights_change_it() {
        let mut curve = example_curve();
        let roi = Region { x: 0, y: 0, width: 32, height: 32 };
        let draw = |curve: &PolyData| render(curve, [0.0; 4], [1.0; 4], 2.0, StrokeJoin::Round, StrokeCap::Butt, roi).unwrap();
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
        let full = render(&curve, [0.0; 4], [0.0, 0.0, 0.0, 1.0], 4.0, StrokeJoin::Round, StrokeCap::Butt, Region { x: 0, y: 0, width: 32, height: 32 }).unwrap();
        assert!(full.iter().any(|p| p.rgba[0] > 0.35 && p.rgba[1] < 0.01 && p.rgba[3] > 0.35));
        let sub = render(&curve, [0.0; 4], [0.0, 0.0, 0.0, 1.0], 4.0, StrokeJoin::Round, StrokeCap::Butt, Region { x: 8, y: 5, width: 16, height: 18 }).unwrap();
        for y in 0..18 { for x in 0..16 { for channel in 0..4 { assert!((sub[y * 16 + x].rgba[channel] - full[(y + 5) * 32 + x + 8].rgba[channel]).abs() <= 0.02); } } }
    }

    #[test]
    fn closed_curve_fills_and_open_curve_does_not() {
        let mut curve = PolyData { vertices: [[4.0, 4.0], [28.0, 4.0], [28.0, 28.0], [4.0, 28.0]].into_iter().map(PolyVertex::new).collect(), closed: true, mode: CurveMode::Nurbs, ..PolyData::default() };
        let region = Region { x: 0, y: 0, width: 32, height: 32 };
        let draw = |curve: &PolyData| render(curve, [2.0, 0.5, 0.25, 0.5], [0.0; 4], 0.0, StrokeJoin::Round, StrokeCap::Butt, region).unwrap();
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
                let pixels = render(&curve, [0.0; 4], [1.0; 4], 20.0, StrokeJoin::Round, cap, roi).unwrap();
                let alpha = |x: usize, y: usize| pixels[y * 80 + x].rgba[3];
                assert_eq!(alpha(11, 20) > 0.5, cap != StrokeCap::Butt);
                assert_eq!(alpha(11, 11) > 0.5, cap == StrokeCap::Square);
                assert_eq!(alpha(68, 20) > 0.5, cap != StrokeCap::Butt);
                assert!(alpha(40, 20) > 0.5);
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
