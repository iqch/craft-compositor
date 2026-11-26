use crate::{MergeOperation, default_generator_width, default_generator_height};
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolyData { pub vertices: Vec<[f32; 2]>, pub closed: bool }

impl Default for PolyData {
    fn default() -> Self { Self { vertices: vec![[100.0, 100.0], [500.0, 100.0], [300.0, 400.0]], closed: true } }
}

impl PolyData {
    pub fn validate(&self) -> Result<(), String> {
        if self.vertices.len() < 2 || self.vertices.len() > 512 { return Err("PolyCurve supports 2..512 vertices".into()); }
        for point in &self.vertices { validate_point(*point)?; }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RampOutput { pub mode: RampMode, pub gradient: RampData }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveInsertion { pub index: usize, pub point: [f32; 2], pub snapped: bool }

pub fn curve_insertion(curve: &PolyData, point: [f32; 2], threshold: f32) -> CurveInsertion {
    let vertices = &curve.vertices;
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
        let curve = PolyData { vertices: vec![[0.0,0.0],[100.0,0.0],[100.0,100.0],[0.0,100.0]], closed: true };
        assert_eq!(curve_insertion(&curve, [3.0,50.0], 8.0), CurveInsertion { index: 4, point: [0.0,50.0], snapped: true });
        assert_eq!(curve_insertion(&curve, [50.0,-20.0], 8.0), CurveInsertion { index: 1, point: [50.0,-20.0], snapped: false });
        let curve = PolyData { vertices: vec![[0.0,0.0],[100.0,0.0]], closed: false };
        assert_eq!(curve_insertion(&curve, [25.0,3.0], 8.0), CurveInsertion { index: 1, point: [25.0,0.0], snapped: true });
        assert_eq!(curve_insertion(&curve, [-20.0,0.0], 8.0).index, 0);
        assert_eq!(curve_insertion(&curve, [120.0,0.0], 8.0).index, 2);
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
    fn generator_operations_round_trip_with_flat_options() {
        for op in [crate::NodeOp::shape_default(), crate::NodeOp::ramp_default(), crate::NodeOp::poly_curve_default()] {
            let value = serde_json::to_value(&op).unwrap();
            assert_eq!(value["use_crop"], true);
            assert_eq!(serde_json::from_value::<crate::NodeOp>(value).unwrap(), op);
        }
    }
}
