use composition_core::{merge_pixel, MergeOperation, NodeOp, Pixel, PolyData, StrokeCap, StrokeJoin};
use composition_node_api::{Raster, Region};
use craft_nurbs::{CurveFile, DebrisBinding, DebrisDisplay, DebrisPhase, NodeId, color::Paint, model::Curve, nurbs::debris::DebrisFrames, prepare::PreparedCurve, raster::Request, geom::Affine};

fn render_native(curve: &Curve, region: Region) -> Result<Vec<Pixel>, String> {
    let prepared = PreparedCurve::new(curve, 0.025, 64).map_err(|error| error.to_string())?;
    let image = prepared.rasterize(Request { view: Affine::IDENTITY, x: region.x as i32, y: region.y as i32, width: region.width, height: region.height, threads: 1 }).map_err(|error| error.to_string())?;
    if image.pixels.len() != region.width as usize * region.height as usize * 4 { return Err("CurveFile raster size mismatch".into()); }
    Ok(image.pixels.chunks_exact(4).map(crate::nurbs_raster::linear_pixel).collect())
}

fn blank(region: Region) -> Vec<Pixel> { vec![Pixel { rgba: [0.0; 4] }; region.width as usize * region.height as usize] }
fn over(under: &mut [Pixel], top: &[Pixel], op: MergeOperation) {
    for (background, foreground) in under.iter_mut().zip(top) { *background = merge_pixel(*foreground, *background, op, 1.0); }
}

fn source_curve(file: &CurveFile, id: NodeId, depth: usize) -> Result<Curve, String> {
    if depth > 1_024 { return Err("Debris source recursion limit".into()); }
    if let Some(native) = file.curves.iter().find(|record| record.id == id) { return Ok(native.curve.clone()); }
    let binding = file.debris.iter().find(|binding| binding.id == id).ok_or("missing Debris source")?;
    let phase = binding.phases.iter().min_by(|a, b| (a.key - binding.blend).abs().total_cmp(&(b.key - binding.blend).abs())).ok_or("Debris has no phase")?;
    materialize_phase(file, binding, phase, depth + 1)
}

fn materialize_phase(file: &CurveFile, binding: &DebrisBinding, phase: &DebrisPhase, depth: usize) -> Result<Curve, String> {
    let source = source_curve(file, phase.source, depth + 1)?;
    let base = file.curves.iter().find(|record| record.id == binding.base).ok_or("missing Debris base")?;
    let target_frames = DebrisFrames::new(&base.curve.path).map_err(|e| e.to_string())?;
    let reference_frames = DebrisFrames::new(&phase.reference).map_err(|e| e.to_string())?;
    let controls = source.path.controls();
    if !phase.anchors.is_empty() && phase.anchors.len() != controls.len() { return Err("Debris anchor/control count mismatch; rebind required".into()); }
    let mut path = source.path.clone();
    for (index, control) in controls.iter().copied().enumerate() {
        let anchor = if let Some(anchor) = phase.anchors.get(index) { *anchor } else {
            reference_frames.project(control.position, 0.0, phase.bind_scale, phase.bind_offset).map_err(|e| e.to_string())?
        };
        let point = target_frames.materialize(anchor, binding.map, binding.scale, binding.offset).map_err(|e| e.to_string())?;
        let mut updated = control;
        updated.position = point;
        path = path.set_control(index, updated).map_err(|e| e.to_string())?;
    }
    let mut result = source;
    result.path = path;
    if binding.display == DebrisDisplay::Outline { result.appearance.fill = Paint::None; }
    Ok(result)
}

fn debris_image(file: &CurveFile, binding: &DebrisBinding, region: Region) -> Result<Vec<Pixel>, String> {
    let mut result = blank(region);
    if binding.display == DebrisDisplay::Mute { return Ok(result); }
    let blend = binding.blend;
    let after = binding.phases.partition_point(|phase| phase.key < blend);
    let (first, second, fraction) = if after == 0 { (0, 0, 0.0) } else if after >= binding.phases.len() { let last = binding.phases.len() - 1; (last, last, 0.0) } else {
        let a = after - 1;
        let b = after;
        let span = binding.phases[b].key - binding.phases[a].key;
        (a, b, ((blend - binding.phases[a].key) / span).clamp(0.0, 1.0))
    };
    let phase_a = &binding.phases[first];
    let a = materialize_phase(file, binding, phase_a, 0)?;
    if a.visible { result = render_native(&a, region)?; }
    if first != second {
        let phase_b = &binding.phases[second];
        let b = materialize_phase(file, binding, phase_b, 0)?;
        let second_image = if b.visible { render_native(&b, region)? } else { blank(region) };
        for (a, b) in result.iter_mut().zip(second_image) { for channel in 0..4 { a.rgba[channel] = a.rgba[channel] * (1.0 - fraction as f32) + b.rgba[channel] * fraction as f32; } }
    }
    Ok(result)
}

fn file_image(file: &CurveFile, edit: &PolyData, stroke: [f32; 4], region: Region) -> Result<Vec<Pixel>, String> {
    let mut file = file.clone();
    let root = file.root;
    if let Some(record) = file.curves.iter_mut().find(|record| record.id == root) {
        if record.curve.path.controls().len() == edit.vertices.len() {
            record.curve.path = edit.native_path(stroke)?;
            record.curve.colored = edit.colored.clone();
        }
    }
    authored_image(&file, region)
}

fn authored_image(file: &CurveFile, region: Region) -> Result<Vec<Pixel>, String> {
    file.validate().map_err(|e| e.to_string())?;
    let mut result = blank(region);
    for record in &file.curves {
        if record.curve.visible { over(&mut result, &render_native(&record.curve, region)?, MergeOperation::Over); }
    }
    for binding in &file.debris { over(&mut result, &debris_image(&file, binding, region)?, MergeOperation::Over); }
    Ok(result)
}

/// Full native bundles from a host, including authored pasted subtrees and live Debris.
/// No PolyData proxy is written over the native controls.
pub(super) fn render_native_bundles(files: &[CurveFile], region: Region) -> Result<Vec<Pixel>, String> {
    let mut result = blank(region);
    for file in files { over(&mut result, &authored_image(file, region)?, MergeOperation::Over); }
    Ok(result)
}

fn plain_image(curve: &PolyData, fill: [f32; 4], stroke: [f32; 4], width: f32, join: StrokeJoin, cap: StrokeCap, quality: Option<[f64; 2]>, region: Region, texture: Option<&Raster>) -> Result<Vec<Pixel>, String> {
    crate::nurbs_raster::render(curve, fill, stroke, width, join, cap, quality, region, texture)
}

pub(super) fn render_stack(op: &NodeOp, region: Region, texture: Option<&Raster>) -> Result<Vec<Pixel>, String> {
    let NodeOp::PolyCurve { curve, extra_curves, primary_enabled, primary_file, primary_blend, fill, stroke, fill_enabled, stroke_enabled, stroke_width, join, cap, adaptive_sampling, max_segment_length_px, max_deviation_px, .. } = op else { return Err("expected PolyCurve".into()); };
    let quality = adaptive_sampling.then_some([*max_segment_length_px, *max_deviation_px]);
    let mut result = if !*primary_enabled { blank(region) } else if let Some(file) = primary_file { file_image(file, curve, *stroke, region)? } else {
        plain_image(curve, if *fill_enabled { *fill } else { [0.0; 4] }, *stroke, if *stroke_enabled { *stroke_width } else { 0.0 }, *join, *cap, quality, region, texture)?
    };
    if *primary_blend != MergeOperation::Over { let mut background = blank(region); over(&mut background, &result, *primary_blend); result = background; }
    for block in extra_curves {
        if !block.enabled { continue; }
        let rendered = if let Some(file) = &block.file { file_image(file, &block.curve, block.stroke, region)? } else {
            plain_image(&block.curve, if block.fill_enabled { block.fill } else { [0.0; 4] }, block.stroke, if block.stroke_enabled { block.stroke_width } else { 0.0 }, block.join, block.cap, quality, region, texture)?
        };
        over(&mut result, &rendered, block.blend);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn native_fixture() -> (PolyData, CurveFile) {
        use craft_nurbs::{color::Color, model::{Appearance, StrokeStyle}};
        let shape = PolyData::default();
        let path = shape.native_path([1.0; 4]).expect("native path");
        let curve = Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: StrokeStyle::new(Paint::solid(Color::WHITE), 6.0) }, colored: shape.colored.clone(), opacity: 1.0, visible: true };
        (shape, CurveFile::new(curve))
    }

    #[test]
    fn curve_file_json_retains_root_and_exact_native_path() {
        let (shape, file) = native_fixture();
        let json = file.to_json().expect("CurveFile JSON");
        let (editable, parsed) = composition_core::parse_polycurve_bundle_json(&json).expect("import");
        assert_eq!(parsed, file);
        assert_eq!(editable.vertices.len(), shape.vertices.len());
        let exported = composition_core::encode_polycurve_bundle_json(&editable, Some(&parsed), [1.0; 4], 6.0).expect("export");
        let restored = CurveFile::from_json(&exported).expect("restored CurveFile");
        assert_eq!(restored, file);
    }

    #[test]
    fn debris_bundle_survives_json_and_rasterizes() {
        use craft_nurbs::{CurveRecord, DebrisDisplay};
        let (shape, mut file) = native_fixture();
        let root = file.root;
        let second = NodeId(2);
        let original = file.curve(root).expect("root").clone();
        file.curves.push(CurveRecord { id: second, name: "shared-source".into(), curve: original.clone() });
        file.debris.push(DebrisBinding { id: NodeId(3), name: "attached".into(), base: root, phases: vec![DebrisPhase { key: 0.0, source: second, reference: original.path.clone(), bind_scale: 1.0, bind_offset: 0.0, bind_map: [0.0, 1.0], anchors: vec![], signature: 0 }], blend: 0.0, scale: 1.0, offset: 0.0, map: [0.0, 1.0], display: DebrisDisplay::Normal });
        file.validate().expect("valid Debris graph");
        let json = file.to_json().expect("Debris JSON");
        let (_, reloaded) = composition_core::parse_polycurve_bundle_json(&json).expect("read full Debris");
        assert_eq!(reloaded, file);
        let region = Region { x: 140, y: 140, width: 16, height: 16 };
        assert_eq!(file_image(&reloaded, &shape, [1.0; 4], region).expect("Debris raster").len(), 256);
    }

    #[test]
    fn at_least_one_curve_and_stack_order() {
        let region = Region { x: 0, y: 0, width: 32, height: 32 };
        let mut op = NodeOp::poly_curve_default();
        if let NodeOp::PolyCurve { curve, fill_enabled, stroke_enabled, extra_curves, .. } = &mut op {
            curve.vertices = vec![[8.0, 8.0].into(), [24.0, 8.0].into()];
            curve.closed = false;
            *fill_enabled = false;
            *stroke_enabled = false;
            let mut extra = composition_core::PolyCurveLayer::default();
            extra.curve.vertices = vec![[8.0, 16.0].into(), [24.0, 16.0].into()];
            extra.curve.closed = false;
            extra.blend = MergeOperation::Plus;
            extra_curves.push(extra);
        }
        assert_eq!(render_stack(&op, region, None).unwrap().len(), 32*32);
    }
}
