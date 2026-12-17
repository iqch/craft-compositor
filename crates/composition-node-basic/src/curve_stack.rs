use composition_core::{merge_pixel, MergeOperation, NodeOp, Pixel, PolyData};
#[cfg(test)]
use composition_core::{StrokeCap, StrokeJoin};
use composition_node_api::{Raster, Region};
use craft_nurbs::{CurveFile, DebrisBinding, DebrisDisplay, DebrisPhase, NodeId, color::{Color, Paint}, model::{Curve, StrokeStyle}, nurbs::debris::DebrisFrames, prepare::PreparedCurve, raster::Request, geom::Affine};

type NativePreparationCache = std::sync::Mutex<std::collections::VecDeque<(Curve, craft_nurbs::color::cms::ColorSettings, std::sync::Arc<PreparedCurve>)>>;
static NATIVE_PREPARATION: NativePreparationCache = std::sync::Mutex::new(std::collections::VecDeque::new());

fn prepare_native(curve:&Curve)->Result<std::sync::Arc<PreparedCurve>,String> {
    let settings=craft_nurbs::color::cms::active_settings();
    let mut cache=NATIVE_PREPARATION.lock().map_err(|_|"native curve preparation cache poisoned")?;
    if let Some(index)=cache.iter().position(|(stored,cms,_)|stored==curve && cms==&settings) {
        let entry=cache.remove(index).expect("valid native preparation index");
        let prepared=std::sync::Arc::clone(&entry.2);cache.push_back(entry);return Ok(prepared);
    }
    let prepared=std::sync::Arc::new(PreparedCurve::new(curve,0.025,64).map_err(|error|error.to_string())?);
    if cache.len()>=16 {cache.pop_front();}
    cache.push_back((curve.clone(),settings,std::sync::Arc::clone(&prepared)));
    Ok(prepared)
}

fn render_native(curve: &Curve, region: Region) -> Result<Vec<Pixel>, String> {
    if !curve.visible || curve.opacity == 0.0 { return Ok(blank(region)); }
    let prepared = prepare_native(curve)?;
    let even_odd_fill = curve.path.has_closed_pastes();
    let mut result = blank(region);
    const TILE: u32 = 512;
    for oy in (0..region.height).step_by(TILE as usize) {
        for ox in (0..region.width).step_by(TILE as usize) {
            let width = TILE.min(region.width - ox);
            let height = TILE.min(region.height - oy);
            let request = Request { view: Affine::IDENTITY, x: i32::try_from(region.x.checked_add(ox).ok_or("CurveFile ROI x overflow")?).map_err(|_| "CurveFile ROI x overflow")?, y: i32::try_from(region.y.checked_add(oy).ok_or("CurveFile ROI y overflow")?).map_err(|_| "CurveFile ROI y overflow")?, width, height, threads: 1 };
            let image = crate::nurbs_raster::rasterize_prepared(&prepared, request, even_odd_fill)?;
            if image.pixels.len() != width as usize * height as usize * 4 { return Err("CurveFile raster size mismatch".into()); }
            for y in 0..height as usize {
                let start = (oy as usize + y) * region.width as usize + ox as usize;
                let row = &image.pixels[y * width as usize * 4..(y + 1) * width as usize * 4];
                for (dst, src) in result[start..start + width as usize].iter_mut().zip(row.chunks_exact(4)) { *dst = crate::nurbs_raster::linear_pixel(src); }
            }
        }
    }
    Ok(result)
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
    let mut source = source_curve(file, phase.source, depth + 1)?;
    let base = file.curve(binding.base).ok_or("missing Debris base")?;
    let target_frames = DebrisFrames::new(&base.path).map_err(|e| e.to_string())?;
    let controls = source.path.controls();
    if !phase.anchors.is_empty() && phase.anchors.len() != controls.len() { return Err("Debris anchor/control count mismatch; rebind required".into()); }
    let deferred = if phase.anchors.is_empty() {
        let reference = DebrisFrames::new(&phase.reference).map_err(|e| e.to_string())?;
        let to_base = base.xf.inverse() * source.xf;
        if !to_base.as_coeffs().iter().all(|v| v.is_finite()) || phase.bind_scale.abs() <= 1e-12 { return Err("Debris deferred binding has a singular frame or scale; rebind required".into()); }
        let count = controls.len() as f64;
        let center = craft_nurbs::geom::Point::new(controls.iter().map(|p| p.position.x / count).sum(), controls.iter().map(|p| p.position.y / count).sum());
        let around = reference.nearest(to_base * center).map_err(|e| e.to_string())?;
        Some((reference, to_base, around))
    } else { None };
    let mut path = source.path.clone();
    for (index, control) in controls.iter().copied().enumerate() {
        let anchor = if let Some(anchor) = phase.anchors.get(index) { *anchor } else {
            let (reference, to_base, around) = deferred.as_ref().ok_or("missing Debris reference")?;
            let mut anchor = reference.project(*to_base * control.position, *around, phase.bind_scale, phase.bind_offset).map_err(|e| e.to_string())?;
            anchor.u = (anchor.u - phase.bind_map[0]) / phase.bind_map[1];
            anchor
        };
        let point = target_frames.materialize(anchor, binding.map, binding.scale, binding.offset).map_err(|e| e.to_string())?;
        let mut updated = control;
        updated.position = point;
        path = path.set_control(index, updated).map_err(|e| e.to_string())?;
    }
    source.path = path;
    source.xf = base.xf;
    source.visible = true;
    Ok(source)
}

fn render_phase(file: &CurveFile, binding: &DebrisBinding, phase: &DebrisPhase, region: Region) -> Result<Vec<Pixel>, String> {
    let mut curve = materialize_phase(file, binding, phase, 0).map_err(|error| format!("Debris {} base {} source {} phase {}: {error}", binding.id, binding.base, phase.source, phase.key))?;
    if binding.display == DebrisDisplay::Outline {
        curve.appearance.fill = Paint::None;
        curve.appearance.stroke = StrokeStyle::new(Paint::solid(Color::BLACK), 1.0);
        curve.colored = None;
    }
    render_native(&curve, region).map_err(|error| format!("Debris {} source {} phase {} raster: {error}", binding.id, phase.source, phase.key))
}

fn debris_image(file: &CurveFile, binding: &DebrisBinding, region: Region) -> Result<Vec<Pixel>, String> {
    if binding.display == DebrisDisplay::Mute { return Ok(blank(region)); }
    let blend = binding.blend;
    let after = binding.phases.partition_point(|phase| phase.key < blend);
    let (first, second, fraction) = if after == 0 { (0, 0, 0.0) } else if after >= binding.phases.len() { let last = binding.phases.len() - 1; (last, last, 0.0) } else if binding.phases[after].key == blend { (after, after, 0.0) } else {
        let a = after - 1;
        let b = after;
        let span = binding.phases[b].key - binding.phases[a].key;
        (a, b, ((blend - binding.phases[a].key) / span).clamp(0.0, 1.0))
    };
    let phase_a = &binding.phases[first];
    let mut result = render_phase(file, binding, phase_a, region)?;
    if first != second {
        let phase_b = &binding.phases[second];
        let second_image = render_phase(file, binding, phase_b, region)?;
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
        if record.curve.visible {
            let image = render_native(&record.curve, region).map_err(|error| format!("CurveFile curve {} raster: {error}", record.id))?;
            over(&mut result, &image, MergeOperation::Over);
        }
    }
    for binding in &file.debris { over(&mut result, &debris_image(file, binding, region)?, MergeOperation::Over); }
    Ok(result)
}

/// Full native bundles from a host, including authored pasted subtrees and live Debris.
/// No PolyData proxy is written over the native controls.
pub(super) fn render_native_bundles(files: &[CurveFile], region: Region) -> Result<Vec<Pixel>, String> {
    let mut result = blank(region);
    for file in files { over(&mut result, &authored_image(file, region)?, MergeOperation::Over); }
    Ok(result)
}

#[cfg(test)]
fn plain_image(curve: &PolyData, fill: [f32; 4], stroke: [f32; 4], width: f32, join: StrokeJoin, cap: StrokeCap, quality: Option<[f64; 2]>, region: Region, texture: Option<&Raster>) -> Result<Vec<Pixel>, String> {
    crate::nurbs_raster::render(curve, fill, stroke, width, join, cap, quality, region, texture)
}

pub(super) fn render_stack(op: &NodeOp, region: Region, texture: Option<&Raster>) -> Result<Vec<Pixel>, String> {
    render_stack_view(op,region,texture,Affine::IDENTITY)
}

fn file_image_view(file:&CurveFile,edit:&PolyData,stroke:[f32;4],region:Region,view:Affine)->Result<Vec<Pixel>,String> {
    if view==Affine::IDENTITY {return file_image(file,edit,stroke,region);}
    let mut transformed=file.clone();
    for record in &mut transformed.curves {record.curve.xf=view*record.curve.xf;}
    file_image(&transformed,edit,stroke,region)
}

pub(crate) fn render_stack_view(op:&NodeOp,region:Region,texture:Option<&Raster>,view:Affine)->Result<Vec<Pixel>,String> {
    let NodeOp::PolyCurve { curve, extra_curves, primary_enabled, primary_file, primary_blend, fill, stroke, fill_enabled, stroke_enabled, stroke_width, join, cap, adaptive_sampling, max_segment_length_px, max_deviation_px, .. } = op else { return Err("expected PolyCurve".into()); };
    let quality = adaptive_sampling.then_some([*max_segment_length_px, *max_deviation_px]);
    let mut result = if !*primary_enabled { blank(region) } else if let Some(file) = primary_file { file_image_view(file, curve, *stroke, region,view)? } else {
        crate::nurbs_raster::render_transformed(curve, if *fill_enabled { *fill } else { [0.0; 4] }, *stroke, if *stroke_enabled { *stroke_width } else { 0.0 }, *join, *cap, quality, region, texture,view)?
    };
    if *primary_blend != MergeOperation::Over { let mut background = blank(region); over(&mut background, &result, *primary_blend); result = background; }
    for block in extra_curves {
        if !block.enabled { continue; }
        let rendered = if let Some(file) = &block.file { file_image_view(file, &block.curve, block.stroke, region,view)? } else {
            crate::nurbs_raster::render_transformed(&block.curve, if block.fill_enabled { block.fill } else { [0.0; 4] }, block.stroke, if block.stroke_enabled { block.stroke_width } else { 0.0 }, block.join, block.cap, quality, region, texture,view)?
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
        file.debris.push(DebrisBinding { cutout: false, id: NodeId(3), name: "attached".into(), base: root, phases: vec![DebrisPhase { key: 0.0, source: second, reference: original.path.clone(), bind_scale: 1.0, bind_offset: 0.0, bind_map: [0.0, 1.0], anchors: vec![], signature: 0 }], blend: 0.0, scale: 1.0, offset: 0.0, map: [0.0, 1.0], display: DebrisDisplay::Normal });
        file.validate().expect("valid Debris graph");
        let json = file.to_json().expect("Debris JSON");
        let (_, reloaded) = composition_core::parse_polycurve_bundle_json(&json).expect("read full Debris");
        assert_eq!(reloaded, file);
        let region = Region { x: 140, y: 140, width: 16, height: 16 };
        assert_eq!(file_image(&reloaded, &shape, [1.0; 4], region).expect("Debris raster").len(), 256);
    }

    fn line_path() -> craft_nurbs::NurbsPath {
        use craft_nurbs::{ControlPoint, NurbsPath, geom::Point};
        NurbsPath::from_controls(vec![ControlPoint::new(Point::new(0.0, 0.0), 1.0), ControlPoint::new(Point::new(100.0, 0.0), 1.0)]).unwrap()
    }

    fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> craft_nurbs::NurbsPath {
        use craft_nurbs::{ControlPoint, NurbsPath, geom::Point};
        let points = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        NurbsPath::with_topology(points.into_iter().map(|(x, y)| ControlPoint::new(Point::new(x, y), 1.0)).collect(), vec![0, 1, 2, 3], true).unwrap()
    }

    fn filled_curve(path: craft_nurbs::NurbsPath, xf: Affine, visible: bool) -> Curve {
        Curve { path, xf, appearance: craft_nurbs::model::Appearance { fill: Paint::solid(Color::WHITE), stroke: StrokeStyle::new(Paint::None, 0.0) }, colored: None, opacity: 1.0, visible }
    }

    fn hidden_debris_fixture() -> CurveFile {
        use craft_nurbs::{CurveRecord, nurbs::debris::DebrisAnchor};
        let guide = line_path();
        let mut file = CurveFile::new(filled_curve(guide.clone(), Affine::translate((20.0, 15.0)), false));
        let source = NodeId(2);
        file.curves.push(CurveRecord { id: source, name: "hidden source".into(), curve: filled_curve(rectangle(0.0, 0.0, 20.0, 20.0), Affine::translate((80.0, 80.0)), false) });
        let anchors = [(0.2, 10.0), (0.4, 10.0), (0.4, 30.0), (0.2, 30.0)].into_iter().map(|(u, normal)| DebrisAnchor { u, tangent: 0.0, normal }).collect();
        file.debris.push(DebrisBinding { cutout: false, id: NodeId(3), name: "attached".into(), base: file.root, phases: vec![DebrisPhase { key: 0.0, source, reference: guide, bind_scale: 1.0, bind_offset: 0.0, bind_map: [0.0, 1.0], anchors, signature: 0 }], blend: 0.0, scale: 1.0, offset: 0.0, map: [0.0, 1.0], display: DebrisDisplay::Normal });
        file.validate().unwrap();
        file
    }

    #[test]
    fn hidden_debris_source_is_visible_only_as_instance_in_base_frame() {
        let mut file = hidden_debris_fixture();
        let roi = Region { x: 0, y: 0, width: 128, height: 128 };
        let original = file.clone();
        let result = authored_image(&file, roi).unwrap();
        assert!(result[35 * 128 + 50].rgba[3] > 0.99);
        assert_eq!(result[90 * 128 + 90].rgba[3], 0.0);
        assert_eq!(file, original);
        file.curves[1].curve.opacity = 0.5;
        let result = authored_image(&file, roi).unwrap();
        assert!((result[35 * 128 + 50].rgba[3] - 0.5).abs() < 0.01);
        file.debris[0].display = DebrisDisplay::Outline;
        let result = authored_image(&file, roi).unwrap();
        assert_eq!(result[35 * 128 + 50].rgba[3], 0.0);
        assert!(result[35 * 128 + 40].rgba[3] > 0.1);
        file.debris[0].display = DebrisDisplay::Mute;
        assert!(authored_image(&file, roi).unwrap().iter().all(|pixel| pixel.rgba == [0.0; 4]));
        file.curves[1].curve.visible = true;
        assert!(authored_image(&file, roi).unwrap()[90 * 128 + 90].rgba[3] > 0.45);
    }

    #[test]
    fn deferred_debris_binding_inverts_reference_map_and_placement() {
        let mut file = hidden_debris_fixture();
        file.curves[1].curve.xf = Affine::translate((25.0, 20.0));
        let binding = &mut file.debris[0];
        binding.map = [0.1, 0.5];
        binding.phases[0].bind_map = binding.map;
        binding.phases[0].anchors.clear();
        let binding = &file.debris[0];
        let evaluated = materialize_phase(&file, binding, &binding.phases[0], 0).unwrap();
        let original = &file.curves[1].curve;
        for (a, b) in evaluated.path.controls().iter().zip(original.path.controls()) {
            assert!((evaluated.xf * a.position).distance(original.xf * b.position) < 1e-5);
        }
    }

    #[test]
    fn muted_debris_remains_available_as_geometry_for_nested_binding() {
        let mut file = hidden_debris_fixture();
        file.debris[0].display = DebrisDisplay::Mute;
        let mut nested = file.debris[0].clone();
        nested.id = NodeId(4);
        nested.phases[0].source = NodeId(3);
        nested.display = DebrisDisplay::Normal;
        file.debris.push(nested);
        let roi = Region { x: 0, y: 0, width: 128, height: 128 };
        assert!(authored_image(&file, roi).unwrap()[35 * 128 + 50].rgba[3] > 0.99);
    }

    #[test]
    fn nested_closed_pastes_have_holes_and_islands_in_both_render_paths() {
        use craft_nurbs::PasteMode;
        let hole = rectangle(24.0, 24.0, 72.0, 72.0).paste_closed_curve(rectangle(40.0, 40.0, 56.0, 56.0), "island".into(), PasteMode::Normalized, 1.0).unwrap();
        let path = rectangle(8.0, 8.0, 88.0, 88.0).paste_closed_curve(hole, "hole".into(), PasteMode::Normalized, 1.0).unwrap();
        let curve = filled_curve(path.clone(), Affine::IDENTITY, true);
        let file = CurveFile::new(curve);
        let roi = Region { x: 0, y: 0, width: 96, height: 96 };
        let check = |pixels: &[Pixel]| {
            assert!(pixels[12 * 96 + 12].rgba[3] > 0.99);
            assert_eq!(pixels[30 * 96 + 30].rgba[3], 0.0);
            assert!(pixels[48 * 96 + 48].rgba[3] > 0.99);
        };
        let (proxy, restored) = composition_core::parse_polycurve_bundle_json(&file.to_json().unwrap()).unwrap();
        let native = render_native_bundles(&[restored.clone()], roi).unwrap();
        check(&native);
        check(&file_image(&restored, &proxy, [1.0; 4], roi).unwrap());
        check(&plain_image(&proxy, [1.0; 4], [0.0; 4], 0.0, StrokeJoin::Round, StrokeCap::Butt, None, roi, None).unwrap());
        let row = authored_image(&restored, Region { x: 5, y: 30, width: 85, height: 1 }).unwrap();
        assert_eq!(row, native[30 * 96 + 5..30 * 96 + 90]);
        let mut disabled = restored;
        disabled.curves[0].curve.path = path.set_paste_enabled("hole", false).unwrap();
        assert!(authored_image(&disabled, roi).unwrap()[30 * 96 + 30].rgba[3] > 0.99);
    }

    #[test]
    fn imported_native_curve_can_cross_a_tile_boundary() {
        let file = CurveFile::new(filled_curve(rectangle(500.0, 3.0, 530.0, 25.0), Affine::IDENTITY, true));
        let roi = Region { x: 0, y: 0, width: 544, height: 32 };
        let pixels = authored_image(&file, roi).unwrap();
        assert!(pixels[10 * 544 + 511].rgba[3] > 0.99);
        assert!(pixels[10 * 544 + 512].rgba[3] > 0.99);
        let band = authored_image(&file, Region { x: 508, y: 10, width: 16, height: 1 }).unwrap();
        assert_eq!(band, pixels[10 * 544 + 508..10 * 544 + 524]);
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
