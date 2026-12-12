use crate::{MergeOperation, default_generator_width, default_generator_height};
use serde::{Deserialize, Serialize};
pub use craft_nurbs::colored::{ColorStroke, ColorMode, Domain, Profile};

fn yes() -> bool { true }
fn over() -> MergeOperation { MergeOperation::Over }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorOptions {
    #[serde(default = "default_generator_width")]
    pub width: u32,
    #[serde(default = "default_generator_height")]
    pub height: u32,
    #[serde(default = "yes")]
    pub use_crop: bool,
    #[serde(default)]
    pub apply: bool,
    #[serde(default = "over")]
    pub operation: MergeOperation,
}

impl Default for GeneratorOptions {
    fn default() -> Self { Self { width: default_generator_width(), height: default_generator_height(), use_crop: true, apply: false, operation: MergeOperation::Over } }
}

impl GeneratorOptions {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=32768).contains(&self.width) || !(1..=32768).contains(&self.height) { return Err("generator fallback size must be within 1..32768".into()); }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeMode { Box, Circle }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RampMode { Linear, Radial, Conical, Heightmap }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeJoin { Miter, Round, Bevel }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeCap { #[default] Butt, Round, Square }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RampVertex { pub point: [f32; 2], pub rgba: [f32; 4] }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RampData { pub start: RampVertex, pub end: RampVertex, #[serde(default)] pub vertices: Vec<RampVertex> }

impl Default for RampData {
    fn default() -> Self { Self { start: RampVertex { point: [100.0, 100.0], rgba: [0.0, 0.0, 0.0, 1.0] }, end: RampVertex { point: [500.0, 100.0], rgba: [1.0; 4] }, vertices: Vec::new() } }
}

impl RampData {
    pub fn validate(&self) -> Result<(), String> {
        if self.vertices.len() > 256 { return Err("Ramp supports at most 256 additional vertices".into()); }
        for vertex in std::iter::once(&self.start).chain(std::iter::once(&self.end)).chain(self.vertices.iter()) { validate_point(vertex.point)?; validate_color(vertex.rgba)?; }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CurveMode {
    #[default]
    Polygon,
    Nurbs,
}

fn unit_weight() -> f64 { 1.0 }

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PolyVertex {
    pub point: [f32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rgba: Option<[f32; 4]>,
    pub weight: f64,
    pub corner: bool,
}

impl PolyVertex {
    pub fn new(point: [f32; 2]) -> Self { Self { point, rgba: None, weight: 1.0, corner: false } }
}

impl From<[f32; 2]> for PolyVertex {
    fn from(point: [f32; 2]) -> Self { Self::new(point) }
}

impl<'de> Deserialize<'de> for PolyVertex {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Point([f32; 2]),
            Vertex { point: [f32; 2], #[serde(default)] rgba: Option<[f32; 4]>, #[serde(default = "unit_weight")] weight: f64, #[serde(default)] corner: bool },
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Point(point) => Self::new(point),
            Wire::Vertex { point, rgba, weight, corner } => Self { point, rgba, weight, corner },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveSource { Local, Input, EditedInput }

impl Default for CurveSource { fn default() -> Self { Self::Local } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplineDomain { Parameter, Length, AcrossStroke }

impl From<Domain> for SplineDomain {
    fn from(domain: Domain) -> Self { match domain { Domain::Parameter => Self::Parameter, Domain::Length => Self::Length } }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplineData { pub profile: Profile, pub domain: SplineDomain }

fn default_curve_name() -> String { "Curve".into() }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolyData {
    #[serde(default = "default_curve_name")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgba: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colored: Option<ColorStroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<craft_nurbs::NurbsPath>,
    pub vertices: Vec<PolyVertex>,
    pub closed: bool,
    #[serde(default)]
    pub mode: CurveMode,
}

impl Default for PolyData {
    fn default() -> Self { Self { vertices: [[100.0, 100.0], [500.0, 100.0], [500.0, 400.0], [100.0, 400.0]].into_iter().map(|point| PolyVertex { rgba: Some([1.0; 4]), ..PolyVertex::new(point) }).collect(), closed: true, mode: CurveMode::Nurbs, name: default_curve_name(), fill_rgba: None, colored: None, native: None } }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolyCurveLayer {
    pub curve: PolyData,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "over")]
    pub blend: MergeOperation,
    #[serde(default = "yes")]
    pub fill_enabled: bool,
    #[serde(default = "yes")]
    pub stroke_enabled: bool,
    #[serde(default)]
    pub fill: [f32; 4],
    #[serde(default = "white")]
    pub stroke: [f32; 4],
    #[serde(default = "default_stroke_width")]
    pub stroke_width: f32,
    #[serde(default = "default_join")]
    pub join: StrokeJoin,
    #[serde(default)]
    pub cap: StrokeCap,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub file: Option<craft_nurbs::CurveFile>,
}
fn white() -> [f32; 4] { [1.0; 4] }
fn default_stroke_width() -> f32 { 2.0 }
fn default_join() -> StrokeJoin { StrokeJoin::Round }
impl Default for PolyCurveLayer {
    fn default() -> Self { Self { curve: PolyData::default(), enabled: true, blend: MergeOperation::Over, fill_enabled: true, stroke_enabled: true, fill: [1.0; 4], stroke: [1.0; 4], stroke_width: 2.0, join: StrokeJoin::Round, cap: StrokeCap::Butt, file_path: String::new(), file: None } }
}
impl PolyCurveLayer {
    pub fn validate(&self) -> Result<(), String> {
        if self.file_path.len() > 32_768 { return Err("CurveFile path too long".into()); }
        if let Some(file) = &self.file { file.validate().map_err(|e| e.to_string())?; }
        self.curve.validate()?;
        validate_color(self.fill)?;
        validate_color(self.stroke)?;
        if !self.stroke_width.is_finite() || !(0.0..=32768.0).contains(&self.stroke_width) { return Err("invalid PolyCurve block stroke width".into()); }
        Ok(())
    }
}

pub fn parse_polycurve_bundle_json(text: &str) -> Result<(PolyData, craft_nurbs::CurveFile), String> {
    let file = craft_nurbs::CurveFile::from_json(text).map_err(|e| e.to_string())?;
    let root = file.curve(file.root).ok_or("CurveFile root not found")?;
    let controls = root.path.controls();
    let corners = root.path.corners();
    if controls.len() < 2 { return Err("CurveFile root has fewer than two controls".into()); }
    let vertices: Vec<PolyVertex> = controls.iter().enumerate().take(512).map(|(index, control)| PolyVertex {
        point: [control.position.x as f32, control.position.y as f32],
        weight: control.weight,
        rgba: Some(native_color(control.color)),
        corner: corners.contains(&index),
    }).collect();
    let curve = PolyData { name: "Curve".to_owned(), fill_rgba: None, colored: root.colored.clone(), native: (controls.len() <= 512).then(|| root.path.clone()), vertices, closed: root.path.is_periodic(), mode: CurveMode::Nurbs };
    curve.validate()?;
    Ok((curve, file))
}

/// Matrix of the authored CurveFile root; PolyData controls remain in root-local coordinates.
pub fn polycurve_root_matrix(source: Option<&craft_nurbs::CurveFile>) -> crate::Matrix3 {
    let Some(root) = source.and_then(|file| file.curve(file.root)) else {
        return [[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]];
    };
    use craft_nurbs::geom::Point;
    let o = root.xf * Point::new(0.0,0.0);
    let x = root.xf * Point::new(1.0,0.0);
    let y = root.xf * Point::new(0.0,1.0);
    [[(x.x-o.x) as f32,(y.x-o.x) as f32,o.x as f32],[(x.y-o.y) as f32,(y.y-o.y) as f32,o.y as f32],[0.0,0.0,1.0]]
}

pub fn polycurve_canvas_proxy(curve: &PolyData, source: Option<&craft_nurbs::CurveFile>, stroke: [f32; 4]) -> Result<PolyData, String> {
    let Some(file) = source else { return Ok(curve.clone()); };
    let root = file.curve(file.root).ok_or("CurveFile root not found")?;
    if root.xf == craft_nurbs::geom::Affine::IDENTITY { return Ok(curve.clone()); }
    let local = if root.path.controls().len() == curve.vertices.len() { curve.native_path(stroke)? } else { root.path.clone() };
    let path = local.transformed(root.xf).map_err(|e| format!("CurveFile root {} canvas transform: {e}", file.root))?;
    let mut result = curve.clone();
    result.vertices = path.controls().iter().enumerate().take(512).map(|(index, control)| PolyVertex {
        point: [control.position.x as f32, control.position.y as f32],
        weight: control.weight,
        rgba: Some(native_color(control.color)),
        corner: path.is_corner(index),
    }).collect();
    result.closed = path.is_periodic();
    result.mode = CurveMode::Nurbs;
    result.native = (path.controls().len() <= 512).then_some(path);
    result.validate()?;
    Ok(result)
}

pub fn encode_polycurve_bundle_json(curve: &PolyData, source: Option<&craft_nurbs::CurveFile>, stroke: [f32; 4], stroke_width: f32) -> Result<String, String> {
    use craft_nurbs::{color::{Color, Paint}, geom::Affine, model::{Appearance, Curve, StrokeStyle}};
    let mut bundle = if let Some(source) = source { source.clone() } else {
        let path = curve.native_path(stroke)?;
        let mut style = StrokeStyle::new(Paint::solid(Color::WHITE), stroke_width as _);
        style.miter_limit = 4.0;
        craft_nurbs::CurveFile::new(Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: style }, colored: curve.colored.clone(), opacity: 1.0, visible: true })
    };
    let root = bundle.root;
    if let Some(record) = bundle.curves.iter_mut().find(|record| record.id == root) {
        if record.curve.path.controls().len() == curve.vertices.len() {
            record.curve.path = curve.native_path(stroke)?;
            record.curve.colored = curve.colored.clone();
        }
    }
    bundle.validate().map_err(|e| e.to_string())?;
    bundle.to_json().map_err(|e| e.to_string())
}

impl PolyData {
    pub fn polygon(points: impl IntoIterator<Item = [f32; 2]>, closed: bool) -> Self {
        Self { vertices: points.into_iter().map(PolyVertex::new).collect(), closed, mode: CurveMode::Polygon, name: default_curve_name(), fill_rgba: None, colored: None, native: None }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.vertices.len() < 2 || self.vertices.len() > 512 { return Err("PolyCurve supports 2..512 vertices".into()); }
        if self.name.len() > 4096 || self.name.chars().any(char::is_control) { return Err("invalid curve name".into()); }
        if let Some(fill) = self.fill_rgba { validate_color(fill)?; }
        if let Some(colored) = &self.colored { colored.validate()?; }
        for vertex in &self.vertices {
            if vertex.point.iter().any(|value| !value.is_finite()) { return Err("invalid curve point".into()); }
            if let Some(rgba) = vertex.rgba { validate_color(rgba)?; }
            if !vertex.weight.is_finite() || !(1e-100..=1e100).contains(&vertex.weight) { return Err("PolyCurve weight must be within 1e-100..1e100".into()); }
        }
        Ok(())
    }

    pub fn control_points(&self) -> Vec<[f32; 2]> {
        self.vertices.iter().map(|vertex| vertex.point).collect()
    }

    pub fn native_path(&self, stroke: [f32; 4]) -> Result<craft_nurbs::NurbsPath, String> {
        use craft_nurbs::{ControlPoint, NurbsPath, geom::Point};
        self.validate()?;
        let controls: Vec<_> = self.vertices.iter().map(|vertex| {
            let weight = if self.mode == CurveMode::Polygon { 1.0 } else { vertex.weight };
            let mut control = ControlPoint::new(Point::new(vertex.point[0] as f64, vertex.point[1] as f64), weight);
            let rgba = vertex.rgba.unwrap_or(stroke);
            control.color = std::array::from_fn(|i| if i == 3 { rgba[i].clamp(0.0, 1.0) as f64 } else { encode_srgb(rgba[i]) as f64 });
            control
        }).collect();
        let periodic = self.closed && self.vertices.len() > 2;
        let corners: Vec<_> = self.vertices.iter().enumerate().filter_map(|(i, vertex)| ((self.mode == CurveMode::Polygon || vertex.corner) && (periodic || (i > 0 && i + 1 < self.vertices.len()))).then_some(i)).collect();
        if self.mode == CurveMode::Nurbs {
            if let Some(path) = &self.native {
                if path.controls().len() == controls.len() && path.is_periodic() == periodic && path.corners() == corners.as_slice() {
                    let mut path = path.clone();
                    for (index, mut control) in controls.iter().copied().enumerate() {
                        let old = path.controls()[index];
                        if [old.position.x as f32, old.position.y as f32] == self.vertices[index].point { control.position = old.position; }
                        if self.vertices[index].rgba.is_some_and(|rgba| rgba == native_color(old.color)) { control.color = old.color; }
                        if old != control { path = path.set_control(index, control).map_err(|error| error.to_string())?; }
                    }
                    return Ok(path);
                }
            }
        }
        NurbsPath::with_topology(controls, corners, periodic).map_err(|error| error.to_string())
    }

    pub fn spline_channels(&self) -> Vec<(&'static str, SplineData)> {
        let Some(style) = &self.colored else { return Vec::new(); };
        vec![("spline.width", SplineData { profile: style.width.clone(), domain: style.width_domain.into() }), ("spline.offset", SplineData { profile: style.offset.clone(), domain: style.offset_domain.into() }), ("spline.opacity", SplineData { profile: style.opacity.clone(), domain: SplineDomain::AcrossStroke })]
    }

    pub fn sampled_outline(&self, stroke: [f32; 4]) -> Result<Vec<[f32; 2]>, String> {
        if self.mode == CurveMode::Polygon {
            let mut points = self.control_points();
            if self.closed && points.len() > 2 { points.push(points[0]); }
            return Ok(points);
        }
        let path = self.native_path(stroke)?;
        let steps = (self.vertices.len() * 24).clamp(96, 4096);
        (0..=steps).map(|i| path.evaluate(i as f64 / steps as f64).map(|p| [p.x as f32, p.y as f32]).map_err(|e| e.to_string())).collect()
    }

    pub fn insertion_preview(&self, point: [f32; 2], threshold: f32, stroke: [f32; 4]) -> Result<CurveInsertion, String> {
        if self.mode == CurveMode::Nurbs {
            let path = self.native_path(stroke)?;
            if let Some((_, position)) = nearest_parameter(&path, point, threshold)? {
                let mut placement = curve_insertion(self, position, f32::MAX);
                placement.point = position;
                placement.snapped = true;
                return Ok(placement);
            }
            return Ok(curve_insertion(self, point, 0.0));
        }
        Ok(curve_insertion(self, point, threshold))
    }

    pub fn insert_at(&mut self, point: [f32; 2], threshold: f32, stroke: [f32; 4]) -> Result<bool, String> {
        if self.vertices.len() >= 512 { return Err("PolyCurve supports at most 512 vertices".into()); }
        if self.mode == CurveMode::Nurbs {
            let path = self.native_path(stroke)?;
            if let Some((parameter, _)) = nearest_parameter(&path, point, threshold)? {
                let refined = path.insert_vertex(parameter).map_err(|e| e.to_string())?;
                if refined.controls().len() > 512 { return Err("refined curve exceeds 512 vertices".into()); }
                self.vertices = refined.controls().iter().enumerate().map(|(index, control)| PolyVertex { point: [control.position.x as f32, control.position.y as f32], rgba: Some(native_color(control.color)), weight: control.weight, corner: refined.is_corner(index) }).collect();
                self.native = Some(refined);
                return Ok(true);
            }
        }
        let placement = curve_insertion(self, point, if self.mode == CurveMode::Polygon { threshold } else { 0.0 });
        if self.vertices.iter().any(|v| v.point == placement.point) { return Ok(false); }
        let mut inserted = PolyVertex::new(placement.point);
        if self.colored.is_some() { inserted.rgba = Some([1.0; 4]); }
        self.vertices.insert(placement.index, inserted);
        self.native = None;
        Ok(true)
    }

    pub fn transformed(&self, origin: [f32; 2], scale: f32, movement: [f32; 2]) -> Result<Self, String> {
        let mut result = self.clone();
        let map = |v: f64, axis: usize| origin[axis] as f64 + (v - origin[axis] as f64) * scale as f64 + movement[axis] as f64;
        if result.native.is_some() && self.mode == CurveMode::Nurbs {
            let mut path = self.native_path([1.0; 4])?;
            for index in 0..path.controls().len() {
                let mut control = path.controls()[index];
                control.position.x = map(control.position.x, 0);
                control.position.y = map(control.position.y, 1);
                path = path.set_control(index, control).map_err(|e| e.to_string())?;
                result.vertices[index].point = [control.position.x as f32, control.position.y as f32];
            }
            result.native = Some(path);
        } else {
            result.native = None;
            for vertex in &mut result.vertices { vertex.point = [map(vertex.point[0] as f64, 0) as f32, map(vertex.point[1] as f64, 1) as f32]; }
        }
        if let Some(colored) = &mut result.colored { colored.offset_amount *= scale as f64; }
        result.validate()?;
        Ok(result)
    }
}

fn native_color(color: [f64; 4]) -> [f32; 4] {
    std::array::from_fn(|i| if i == 3 { color[i] as f32 } else if color[i] <= 0.04045 { (color[i] / 12.92) as f32 } else { ((color[i] + 0.055) / 1.055).powf(2.4) as f32 })
}

fn nearest_parameter(path: &craft_nurbs::NurbsPath, point: [f32; 2], threshold: f32) -> Result<Option<(f64, [f32; 2])>, String> {
    let distance = |u: f64| -> Result<(f64, [f32; 2]), String> {
        let p = path.evaluate(u).map_err(|e| e.to_string())?;
        Ok(((p.x - point[0] as f64).powi(2) + (p.y - point[1] as f64).powi(2), [p.x as f32, p.y as f32]))
    };
    let mut knots = path.knots();
    knots.sort_by(f64::total_cmp);
    knots.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let mut best = (f64::INFINITY, 0.0, 0.0, 1.0);
    for span in knots.windows(2) {
        let (a, b) = (span[0], span[1]);
        for i in 0..=16 {
            let u = a + (b - a) * i as f64 / 16.0;
            let d = distance(u)?.0;
            if d < best.0 { best = (d, u, (u - (b-a)/16.0).max(a), (u + (b-a)/16.0).min(b)); }
        }
    }
    let (mut lo, mut hi) = (best.2, best.3);
    for _ in 0..30 {
        let a = lo + (hi - lo) / 3.0;
        let b = hi - (hi - lo) / 3.0;
        if distance(a)?.0 < distance(b)?.0 { hi = b; } else { lo = a; }
    }
    let refined = (lo + hi) * 0.5;
    let u = if distance(refined)?.0 < best.0 { refined } else { best.1 };
    let (d, p) = distance(u)?;
    if (!path.is_periodic() && (u <= 1e-6 || u >= 1.0 - 1e-6)) || d > (threshold.max(0.0) as f64).powi(2) { return Ok(None); }
    Ok(Some((u, p)))
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RampOutput { pub mode: RampMode, pub gradient: RampData }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveInsertion { pub index: usize, pub point: [f32; 2], pub snapped: bool }

pub fn curve_insertion(curve: &PolyData, point: [f32; 2], threshold: f32) -> CurveInsertion {
    let vertices = curve.control_points();
    let n = vertices.len();
    if n < 2 { return CurveInsertion { index: n, point, snapped: false }; }
    let distance2 = |a: [f32; 2], b: [f32; 2]| (a[0]-b[0]).powi(2) + (a[1]-b[1]).powi(2);
    let nearest = vertices.iter().enumerate().min_by(|(_, a), (_, b)| distance2(**a, point).total_cmp(&distance2(**b, point))).map(|(i, _)| i).unwrap_or(0);
    let edge_count = if curve.closed { n } else { n-1 };
    let mut best = (f32::INFINITY, 0, point, false);
    for i in 0..edge_count {
        let a = vertices[i]; let b = vertices[(i+1)%n];
        let d = [b[0]-a[0], b[1]-a[1]];
        let len2 = d[0]*d[0]+d[1]*d[1];
        if len2 <= f32::EPSILON { continue; }
        let t = (((point[0]-a[0])*d[0]+(point[1]-a[1])*d[1])/len2).clamp(0.0, 1.0);
        let projection = [a[0]+t*d[0], a[1]+t*d[1]];
        let distance = distance2(projection, point);
        if distance < best.0 { best = (distance, i, projection, t > 0.0 && t < 1.0); }
    }
    let snapped = best.3 && best.0 <= threshold.max(0.0).powi(2);
    if !snapped && !curve.closed && (nearest == 0 || nearest == n-1) {
        return CurveInsertion { index: if nearest == 0 { 0 } else { n }, point, snapped: false };
    }
    CurveInsertion { index: best.1+1, point: if snapped { best.2 } else { point }, snapped }
}

pub fn conical_position(data: &RampData, point: [f32; 2]) -> f32 {
    let axis = [data.end.point[0]-data.start.point[0], data.end.point[1]-data.start.point[1]];
    let delta = [point[0]-data.start.point[0], point[1]-data.start.point[1]];
    if axis[0]*axis[0]+axis[1]*axis[1] <= f32::EPSILON || delta[0]*delta[0]+delta[1]*delta[1] <= f32::EPSILON { return 0.0; }
    (axis[0]*delta[1]-axis[1]*delta[0]).atan2(axis[0]*delta[0]+axis[1]*delta[1]).rem_euclid(std::f32::consts::TAU)/std::f32::consts::TAU
}

pub fn seed_conical_vertices(data: &mut RampData) {
    if !data.vertices.is_empty() { return; }
    let origin = data.start.point;
    let mut delta = [data.end.point[0]-origin[0], data.end.point[1]-origin[1]];
    if delta[0]*delta[0]+delta[1]*delta[1] <= f32::EPSILON { delta = [100.0, 0.0]; }
    for (direction, rgba) in [(0.65, data.start.rgba), (-0.65, data.end.rgba)] {
        let point = [ (origin[0]+delta[0]*direction).clamp(-32768.0, 32768.0), (origin[1]+delta[1]*direction).clamp(-32768.0, 32768.0) ];
        data.vertices.push(RampVertex { point, rgba });
    }
}

pub fn ramp_stops(data: &RampData, mode: RampMode) -> Vec<(f32, [f32; 4])> {
    if mode != RampMode::Conical { return gradient_stops(data); }
    let mut stops: Vec<_> = data.vertices.iter().filter(|v| v.point != data.start.point).map(|v| (conical_position(data, v.point), v.rgba)).collect();
    if stops.is_empty() { stops.extend([(0.0, data.start.rgba), (0.5, data.end.rgba)]); }
    stops.sort_by(|a,b| a.0.total_cmp(&b.0));
    stops.dedup_by(|a,b| (a.0-b.0).abs() <= f32::EPSILON);
    stops
}

pub fn ramp_color(stops: &[(f32, [f32; 4])], mode: RampMode, t: f32) -> [f32; 4] {
    if mode != RampMode::Conical { return gradient_color(stops, t); }
    let Some(first) = stops.first() else { return [0.0; 4]; };
    let last = stops.last().unwrap_or(first);
    let t = t.rem_euclid(1.0);
    if t >= first.0 && t <= last.0 { return gradient_color(stops, t); }
    let adjusted = if t < first.0 { t+1.0 } else { t };
    let weight = ((adjusted-last.0)/(first.0+1.0-last.0).max(f32::EPSILON)).clamp(0.0, 1.0);
    std::array::from_fn(|i| last.1[i]+(first.1[i]-last.1[i])*weight)
}

fn encode_srgb(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.0031308 { 12.92 * value } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

pub fn validate_point(point: [f32; 2]) -> Result<(), String> {
    if point.iter().any(|v| !v.is_finite() || v.abs() > 32768.0) { return Err("invalid drawing point".into()); }
    Ok(())
}

pub fn validate_color(rgba: [f32; 4]) -> Result<(), String> {
    if rgba.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&rgba[3]) { return Err("invalid RGBA color".into()); }
    Ok(())
}

pub fn gradient_stops(data: &RampData) -> Vec<(f32, [f32; 4])> {
    let delta = [data.end.point[0] - data.start.point[0], data.end.point[1] - data.start.point[1]];
    let length = delta[0] * delta[0] + delta[1] * delta[1];
    let mut stops = vec![(0.0, data.start.rgba), (1.0, data.end.rgba)];
    if length > f32::EPSILON {
        for vertex in &data.vertices {
            let t = ((vertex.point[0] - data.start.point[0]) * delta[0] + (vertex.point[1] - data.start.point[1]) * delta[1]) / length;
            if (0.0..=1.0).contains(&t) { stops.push((t, vertex.rgba)); }
        }
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops
}

pub fn gradient_color(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let Some(first) = stops.first() else { return [0.0; 4]; };
    let t = t.clamp(0.0, 1.0);
    if t <= first.0 { return first.1; }
    for pair in stops.windows(2) {
        if t <= pair[1].0 {
            let fraction = ((t - pair[0].0) / (pair[1].0 - pair[0].0).max(f32::EPSILON)).clamp(0.0, 1.0);
            return std::array::from_fn(|i| pair[0].1[i] + (pair[1].1[i] - pair[0].1[i]) * fraction);
        }
    }
    stops.last().map(|v| v.1).unwrap_or(first.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gradient_projects_points_and_excludes_outside_segment() {
        let mut ramp = RampData::default();
        ramp.vertices.push(RampVertex { point: [300.0, 999.0], rgba: [1.0, 0.0, 0.0, 0.5] });
        ramp.vertices.push(RampVertex { point: [900.0, 100.0], rgba: [0.0; 4] });
        let stops = gradient_stops(&ramp);
        assert_eq!(stops.len(), 3);
        assert_eq!(gradient_color(&stops, 0.5), [1.0, 0.0, 0.0, 0.5]);
    }
    #[test]
    fn polycurve_inserts_on_nearest_edge_or_extends_open_end() {
        let curve = PolyData::polygon([[0.0,0.0],[100.0,0.0],[100.0,100.0],[0.0,100.0]], true);
        assert_eq!(curve_insertion(&curve, [3.0,50.0], 8.0), CurveInsertion { index: 4, point: [0.0,50.0], snapped: true });
        assert_eq!(curve_insertion(&curve, [50.0,-20.0], 8.0), CurveInsertion { index: 1, point: [50.0,-20.0], snapped: false });
        let curve = PolyData::polygon([[0.0,0.0],[100.0,0.0]], false);
        assert_eq!(curve_insertion(&curve, [25.0,3.0], 8.0), CurveInsertion { index: 1, point: [25.0,0.0], snapped: true });
        assert_eq!(curve_insertion(&curve, [-20.0,0.0], 8.0).index, 0);
        assert_eq!(curve_insertion(&curve, [120.0,0.0], 8.0).index, 2);
    }

    #[test]
    fn polycurve_migrates_legacy_points_and_new_nodes_default_to_nurbs() {
        let legacy: PolyData = serde_json::from_str(r#"{"vertices":[[1,2],[3,4]],"closed":false}"#).unwrap();
        assert_eq!(legacy.mode, CurveMode::Polygon);
        assert_eq!(legacy.vertices[0], PolyVertex::new([1.0, 2.0]));
        let mut curve = PolyData::default();
        assert_eq!(curve.mode, CurveMode::Nurbs);
        assert!(curve.vertices.iter().all(|vertex| vertex.rgba == Some([1.0; 4])));
        curve.vertices[1].weight = 2.5;
        curve.vertices[1].corner = true;
        curve.vertices[1].rgba = Some([0.2, 0.4, 0.8, 0.5]);
        assert_eq!(serde_json::from_str::<PolyData>(&serde_json::to_string(&curve).unwrap()).unwrap(), curve);
        assert!(curve.validate().is_ok());
        curve.vertices[1].weight = 0.0;
        assert!(curve.validate().is_err());
    }

    #[test]
    fn conical_stops_depend_on_angle_not_radius_and_wrap() {
        let mut data = RampData { start: RampVertex { point:[0.0,0.0], rgba:[0.0;4] }, end: RampVertex { point:[1.0,0.0], rgba:[0.0;4] }, vertices: vec![RampVertex {point:[0.0,2.0], rgba:[1.0,0.0,0.0,1.0]}, RampVertex {point:[0.0,-20.0], rgba:[0.0,0.0,1.0,1.0]}] };
        let stops = ramp_stops(&data, RampMode::Conical);
        assert!((stops[0].0-0.25).abs()<1e-6 && (stops[1].0-0.75).abs()<1e-6);
        assert_eq!(ramp_color(&stops, RampMode::Conical, 0.0), [0.5,0.0,0.5,1.0]);
        assert_eq!(ramp_color(&stops, RampMode::Conical, 1.0), [0.5,0.0,0.5,1.0]);
        data.vertices[0].point = [0.0, 12.0];
        assert_eq!(ramp_stops(&data,RampMode::Conical),stops);
        data.end.point = [0.0,1.0];
        assert!((conical_position(&data, [0.0,12.0])).abs()<1e-6);
    }

    #[test]
    fn newly_inserted_colored_control_is_opaque_white() {
        let mut curve = PolyData::default();
        curve.colored = Some(Default::default());
        let prior = curve.vertices.len();
        assert!(curve.insert_at([200.0, -50.0], 0.0, [1.0; 4]).unwrap());
        assert_eq!(curve.vertices.len(), prior + 1);
        assert!(curve.vertices.iter().all(|vertex| vertex.rgba == Some([1.0; 4])));
    }

    #[test]
    fn polycurve_cap_round_trips_and_legacy_defaults_to_butt() {
        let mut op = crate::NodeOp::poly_curve_default();
        let crate::NodeOp::PolyCurve { cap, .. } = &mut op else { unreachable!() };
        *cap = StrokeCap::Square;
        let mut wire = serde_json::to_value(&op).unwrap();
        assert_eq!(wire["cap"], "square");
        assert_eq!(serde_json::from_value::<crate::NodeOp>(wire.clone()).unwrap(), op);
        wire.as_object_mut().unwrap().remove("cap");
        assert!(matches!(serde_json::from_value::<crate::NodeOp>(wire).unwrap(), crate::NodeOp::PolyCurve { cap: StrokeCap::Butt, .. }));
    }

    #[test]
    fn polycurve_sampling_defaults_and_serialized_parameters() {
        let mut wire = serde_json::to_value(crate::NodeOp::poly_curve_default()).unwrap();
        assert_eq!(wire["adaptive_sampling"], true);
        assert_eq!(wire["max_segment_length_px"], 2.0);
        assert_eq!(wire["max_deviation_px"], 0.25);
        for name in ["adaptive_sampling", "max_segment_length_px", "max_deviation_px"] { wire.as_object_mut().unwrap().remove(name); }
        let migrated = serde_json::from_value::<crate::NodeOp>(wire).unwrap();
        assert_eq!(migrated, crate::NodeOp::poly_curve_default());
        let mut edited = migrated;
        let crate::NodeOp::PolyCurve { adaptive_sampling, max_segment_length_px, max_deviation_px, .. } = &mut edited else { unreachable!() };
        *adaptive_sampling = false;
        *max_segment_length_px = 1.0;
        *max_deviation_px = 0.125;
        assert!(edited.validate().is_ok());
        assert_eq!(serde_json::from_value::<crate::NodeOp>(serde_json::to_value(&edited).unwrap()).unwrap(), edited);
        for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut invalid_op = edited.clone();
            let crate::NodeOp::PolyCurve { max_segment_length_px, .. } = &mut invalid_op else { unreachable!() };
            *max_segment_length_px = invalid;
            assert!(invalid_op.validate().is_err());
            let mut invalid_op = edited.clone();
            let crate::NodeOp::PolyCurve { max_deviation_px, .. } = &mut invalid_op else { unreachable!() };
            *max_deviation_px = invalid;
            assert!(invalid_op.validate().is_err());
        }
    }

    #[test]
    fn generator_operations_round_trip_with_flat_options() {
        for op in [crate::NodeOp::shape_default(), crate::NodeOp::ramp_default(), crate::NodeOp::poly_curve_default()] {
            let value = serde_json::to_value(&op).unwrap();
            assert_eq!(value["use_crop"], true);
            assert_eq!(serde_json::from_value::<crate::NodeOp>(value).unwrap(), op);
        }
    }
}

#[cfg(test)]
mod curve_refinement_tests {
    use super::*;

    #[test]
    fn inserted_knot_survives_json_and_pan_without_reshaping() {
        let mut curve = PolyData { vertices: [[10.0, 20.0], [20.0, 3.0], [40.0, 2.0], [50.0, 20.0]].into_iter().map(PolyVertex::new).collect(), closed: false, ..PolyData::default() };
        curve.name = "refined".into();
        curve.vertices[1].weight = 2.0;
        let stroke = [1.0; 4];
        let before = curve.native_path(stroke).unwrap();
        let p = before.evaluate(0.371).unwrap();
        assert!(curve.insert_at([p.x as f32, p.y as f32], 0.1, stroke).unwrap());
        assert_eq!(curve.vertices.len(), 5);
        assert!(curve.native.is_some());
        let restored: PolyData = serde_json::from_str(&serde_json::to_string(&curve).unwrap()).unwrap();
        let after = restored.native_path(stroke).unwrap();
        let shifted = restored.transformed([10.0, 20.0], 2.0, [3.0, -2.0]).unwrap();
        let shifted_path = shifted.native_path(stroke).unwrap();
        assert_eq!(shifted.name, "refined");
        for i in 0..=100 {
            let t = i as f64 / 100.0;
            let a = before.evaluate(t).unwrap();
            let b = after.evaluate(t).unwrap();
            let c = shifted_path.evaluate(t).unwrap();
            assert!((a.x-b.x).abs() < 1e-6 && (a.y-b.y).abs() < 1e-6);
            assert!((c.x-(10.0+(a.x-10.0)*2.0+3.0)).abs() < 1e-6 && (c.y-(20.0+(a.y-20.0)*2.0-2.0)).abs() < 1e-6);
        }
    }

    #[test]
    fn spline_domains_distinguish_longitudinal_and_transverse_profiles() {
        let mut curve = PolyData::default();
        assert!(curve.spline_channels().is_empty());
        let mut style = ColorStroke::default();
        style.width_domain = Domain::Length;
        curve.colored = Some(style);
        let channels = curve.spline_channels();
        assert_eq!(channels.len(), 3);
        assert_eq!(channels[0].1.domain, SplineDomain::Length);
        assert_eq!(channels[2].1.domain, SplineDomain::AcrossStroke);
    }
}
