use composition_core::{Pixel, PolyData};
use composition_node_api::Raster;
use std::collections::HashMap;

struct Segment {
    start: [f32; 2],
    delta: [f32; 2],
    squared_length: f32,
    distance: f32,
    length: f32,
}

pub(super) struct CurveTextureMap {
    segments: Vec<Segment>,
    cells: HashMap<(i32, i32), Vec<usize>>,
    cell_size: f32,
    total_length: f32,
    width: f32,
}

impl CurveTextureMap {
    pub fn new(curve: &PolyData, stroke: [f32; 4], width: f32) -> Result<Self, String> {
        let path = curve.native_path(stroke)?;
        let control_length: f32 = curve.vertices.windows(2).map(|vertices| {
            let dx = vertices[1].point[0] - vertices[0].point[0];
            let dy = vertices[1].point[1] - vertices[0].point[1];
            dx.hypot(dy)
        }).sum();
        let count = ((control_length / 1.5).ceil() as usize).clamp(128, 8192);
        let mut samples = Vec::with_capacity(count + 1);
        for index in 0..=count {
            let point = path.evaluate(index as f64 / count as f64).map_err(|error| error.to_string())?;
            samples.push([point.x as f32, point.y as f32]);
        }
        let mut segments = Vec::with_capacity(count);
        let mut total_length = 0.0;
        for pair in samples.windows(2) {
            let delta = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
            let length = delta[0].hypot(delta[1]);
            if length <= 1e-6 { continue; }
            segments.push(Segment { start: pair[0], delta, squared_length: length * length, distance: total_length, length });
            total_length += length;
        }
        let offset = curve.colored.as_ref().map_or(0.0, |style| style.offset_amount.abs() as f32);
        let margin = width.max(1.0) * 2.0 + offset + 8.0;
        let cell_size = margin.max(32.0);
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (index, segment) in segments.iter().enumerate() {
            let end = [segment.start[0] + segment.delta[0], segment.start[1] + segment.delta[1]];
            let min_x = ((segment.start[0].min(end[0]) - margin) / cell_size).floor() as i32;
            let min_y = ((segment.start[1].min(end[1]) - margin) / cell_size).floor() as i32;
            let max_x = ((segment.start[0].max(end[0]) + margin) / cell_size).floor() as i32;
            let max_y = ((segment.start[1].max(end[1]) + margin) / cell_size).floor() as i32;
            for cy in min_y..=max_y { for cx in min_x..=max_x { cells.entry((cx, cy)).or_default().push(index); } }
        }
        Ok(Self { segments, cells, cell_size, total_length, width: width.max(1e-6) })
    }

    pub fn sample(&self, point: [f32; 2], texture: &Raster) -> Pixel {
        let key = ((point[0] / self.cell_size).floor() as i32, (point[1] / self.cell_size).floor() as i32);
        let candidates = self.cells.get(&key);
        let mut nearest = (f32::INFINITY, 0.0, 0.0);
        let mut consider = |index: usize| {
            let segment = &self.segments[index];
            let vector = [point[0] - segment.start[0], point[1] - segment.start[1]];
            let t = ((vector[0] * segment.delta[0] + vector[1] * segment.delta[1]) / segment.squared_length).clamp(0.0, 1.0);
            let offset = [vector[0] - segment.delta[0] * t, vector[1] - segment.delta[1] * t];
            let squared_distance = offset[0] * offset[0] + offset[1] * offset[1];
            if squared_distance < nearest.0 {
                let side = (segment.delta[0] * vector[1] - segment.delta[1] * vector[0]) / segment.length;
                nearest = (squared_distance, (segment.distance + segment.length * t) / self.total_length.max(1e-6), side);
            }
        };
        if let Some(indices) = candidates { for &index in indices { consider(index); } }
        else { for index in 0..self.segments.len() { consider(index); } }
        if !nearest.0.is_finite() { return Pixel { rgba: [0.0; 4] }; }
        let u = nearest.1.clamp(0.0, 1.0);
        let v = (0.5 + nearest.2 / self.width).clamp(0.0, 1.0);
        sample_bilinear(texture, u, v)
    }
}

fn sample_bilinear(texture: &Raster, u: f32, v: f32) -> Pixel {
    let width = texture.region.width as usize;
    let height = texture.region.height as usize;
    if width == 0 || height == 0 { return Pixel { rgba: [0.0; 4] }; }
    let x = u * (width.saturating_sub(1)) as f32;
    let y = v * (height.saturating_sub(1)) as f32;
    let left = x.floor() as usize;
    let top = y.floor() as usize;
    let right = (left + 1).min(width - 1);
    let bottom = (top + 1).min(height - 1);
    let tx = x - left as f32;
    let ty = y - top as f32;
    let top_a = texture.pixels[top * width + left].rgba;
    let top_b = texture.pixels[top * width + right].rgba;
    let bottom_a = texture.pixels[bottom * width + left].rgba;
    let bottom_b = texture.pixels[bottom * width + right].rgba;
    Pixel { rgba: std::array::from_fn(|channel| {
        let upper = top_a[channel] * (1.0 - tx) + top_b[channel] * tx;
        let lower = bottom_a[channel] * (1.0 - tx) + bottom_b[channel] * tx;
        upper * (1.0 - ty) + lower * ty
    }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{CurveMode, PolyVertex};
    use composition_node_api::Region;

    #[test]
    fn maps_raster_along_native_centerline() {
        let curve = PolyData { vertices: vec![PolyVertex::new([10.0, 20.0]), PolyVertex::new([90.0, 20.0])], mode: CurveMode::Nurbs, colored: Some(Default::default()), closed: false, ..Default::default() };
        let mapping = CurveTextureMap::new(&curve, [1.0; 4], 12.0).unwrap();
        let pixels: Vec<_> = (0..4).map(|index| Pixel::from_straight([index as f32 / 3.0, 0.0, 0.0, 1.0])).collect();
        let raster = Raster::new(Region { x: 0, y: 0, width: 4, height: 1 }, pixels).unwrap();
        assert!(mapping.sample([80.0, 20.0], &raster).rgba[0] > mapping.sample([20.0, 20.0], &raster).rgba[0]);
    }
}
