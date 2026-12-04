use super::{copy_metadata_from, description_size, sample_pixel};
use composition_core::{FieldVectorMode, Node, NodeOp, PatternSettings, Pixel};
use composition_core::find_pattern;
use composition_node_api::{Channel, Packet, Raster, RenderRequest, UpstreamRequests, RASTER_CHANNEL};
use craft_patterns::{Pattern, Sampler, VectorMode, render_scalar_into, render_vector_into};

fn upstream_pattern(settings: &PatternSettings) -> Result<Pattern, String> {
    find_pattern(&settings.pattern)
        .ok_or_else(|| format!("unknown craft-patterns pattern: {}", settings.pattern))
}

fn sampler(settings: &PatternSettings) -> Sampler {
    Sampler { seed: settings.seed, frequency: settings.frequency, zoom: settings.zoom, rotate: settings.rotate, offset: settings.offset, octaves: settings.octaves,
        lacunarity: settings.lacunarity, gain: settings.gain, time: settings.time, period: settings.period }
}

fn vector_mode(mode: FieldVectorMode) -> VectorMode {
    match mode {
        FieldVectorMode::Independent => VectorMode::Independent,
        FieldVectorMode::Gradient => VectorMode::Gradient,
        FieldVectorMode::Curl => VectorMode::Curl,
    }
}

pub(super) fn render(node: &Node, request: RenderRequest) -> Result<Packet, String> {
    let (settings, vector_mode) = match &node.op {
        NodeOp::Pattern { settings } => (settings, None),
        NodeOp::VectorField { settings, mode } => (settings, Some(vector_mode(*mode))),
        _ => return Err("Craft Patterns generator called for a different node kind".into()),
    };
    settings.validate()?;
    let pattern = upstream_pattern(settings)?;
    let context = sampler(settings);
    let count = (request.region.width as usize).checked_mul(request.region.height as usize)
        .ok_or("Craft Patterns output pixel count overflow")?;
    // Use the library's absolute-origin, allocation-free raster adapters. ROI
    // coordinates are global image pixels, never re-based to the tile origin.
    let origin = [i32::try_from(request.region.x).map_err(|_| "Pattern ROI X exceeds i32")?,
        i32::try_from(request.region.y).map_err(|_| "Pattern ROI Y exceeds i32")?];
    let size = [request.region.width as usize, request.region.height as usize];
    let pixels: Vec<Pixel> = if let Some(mode) = vector_mode {
        let mut plane = vec![[0.0_f32; 2]; count];
        render_vector_into(pattern, mode, &context, origin, size, settings.pixel_scale, &mut plane).map_err(|error| format!("Craft Patterns vector render: {error:?}"))?;
        plane.into_iter().map(|[vx, vy]| Pixel::from_straight([vx, vy, 0.0, 1.0])).collect()
    } else {
        let mut plane = vec![0.0_f32; count];
        render_scalar_into(pattern, &context, origin, size, settings.pixel_scale, &mut plane).map_err(|error| format!("Craft Patterns scalar render: {error:?}"))?;
        plane.into_iter().map(|value| Pixel::from_straight([value, value, value, 1.0])).collect()
    };
    let mut packet = Packet::new();
    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
    Ok(packet)
}

pub(super) fn displace(node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
    let NodeOp::Displace { amount, border, interpolation } = &node.op else { return Err("Displace adapter called for different node kind".into()); };
    if node.inputs.first().and_then(|input| *input).is_none() { return Err("Displace requires an input raster".into()); }
    if node.inputs.get(1).and_then(|input| *input).is_none() { return Ok((*upstream.input(0, request)?).clone()); }
    let radius = amount[0].abs().max(amount[1].abs()).ceil() as u32 + match interpolation {
        composition_core::InterpolationMode::NearestPoint => 1,
        composition_core::InterpolationMode::Bilinear => 2,
        composition_core::InterpolationMode::Bicubic => 3,
    };
    let source_desc = upstream.input_output_description(0)?;
    let source_size = source_desc.as_ref().and_then(description_size).unwrap_or([request.canvas.0, request.canvas.1]);
    let expanded = request.region.expand(radius, request.canvas);
    let source = upstream.input(0, request.with_region(expanded)?)?;
    let original = source.raster(RASTER_CHANNEL).or_else(|_| source.raster("RGBA"))?;
    let field = upstream.input(1, request)?;
    let vectors = field.raster(RASTER_CHANNEL).or_else(|_| field.raster("RGBA"))?;
    if vectors.region != request.region { return Err("Displace vector input must cover requested absolute ROI".into()); }
    let mut pixels = Vec::with_capacity((request.region.width as usize) * (request.region.height as usize));
    let fallback = Pixel::from_straight([0.0; 4]);
    for local_y in 0..request.region.height {
        for local_x in 0..request.region.width {
            let index = local_y as usize * request.region.width as usize + local_x as usize;
            let vector = vectors.pixels[index].straight();
            let dx = if vector[0].is_finite() { vector[0].clamp(-1.0, 1.0) * amount[0] } else { 0.0 };
            let dy = if vector[1].is_finite() { vector[1].clamp(-1.0, 1.0) * amount[1] } else { 0.0 };
            let sx = (request.region.x + local_x) as f32 + dx;
            let sy = (request.region.y + local_y) as f32 + dy;
            pixels.push(sample_pixel(original, source_size, sx, sy, *border, *interpolation, fallback));
        }
    }
    let mut packet = Packet::new();
    copy_metadata_from(&source, &mut packet)?;
    packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
    if let Some(stamp) = super::latest_dirty(source.dirty(), field.dirty()) { packet.set_dirty(stamp); }
    Ok(packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{FitBorderMode, Graph, InterpolationMode};
    use craft_patterns::sample_scalar;
    use composition_node_api::{OutputDescription, Region};
    use std::sync::Arc;

    fn request(region: Region) -> RenderRequest { RenderRequest { region, frame: 10, canvas: (96, 80) } }

    fn scalar(pattern: &str, region: Region, seed: u32, time: f32, period: Option<[f32; 2]>) -> Vec<Pixel> {
        let mut settings = PatternSettings::default();
        settings.pattern = pattern.into();
        settings.seed = seed;
        settings.time = time;
        settings.period = period;
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Pattern { settings }, "Pattern").unwrap();
        render(graph.node(id).unwrap(), request(region)).unwrap().raster(RASTER_CHANNEL).unwrap().pixels.to_vec()
    }

    fn named(needle: &str) -> String {
        Pattern::ALL.iter().find(|p| p.name().to_ascii_lowercase().contains(needle)).expect("library preset category").name().into()
    }

    #[test]
    fn scalar_fields_reproducible_for_full_and_absolute_sub_roi() {
        let full = Region { x: 0, y: 0, width: 96, height: 80 };
        let crop = Region { x: 21, y: 17, width: 23, height: 19 };
        for pattern in [named("perlin"), named("fbm"), named("worley"), named("marble"), named("checker")] {
            let whole = scalar(&pattern, full, 1234, 10.25, None);
            let tile = scalar(&pattern, crop, 1234, 10.25, None);
            assert_eq!(tile, scalar(&pattern, crop, 1234, 10.25, None), "determinism: {pattern}");
            for y in 0..crop.height as usize {
                for x in 0..crop.width as usize {
                    assert_eq!(whole[(crop.y as usize + y) * full.width as usize + crop.x as usize + x], tile[y * crop.width as usize + x], "absolute ROI: {pattern} ({x},{y})");
                }
            }
        }
    }

    #[test]
    fn zoom_changes_scalar_spatial_frequency_but_preserves_absolute_roi() {
        let full = Region { x: 0, y: 0, width: 96, height: 80 };
        let crop = Region { x: 17, y: 12, width: 24, height: 20 };
        let mut settings = PatternSettings::default();
        settings.pattern = named("perlin");
        settings.seed = 73;
        settings.time = 8.25;
        settings.period = Some([8.0, 8.0]);
        let mut originals = Vec::new();
        for zoom in [0.5_f32, 1.0, 2.0, 2.25] {
            settings.zoom = zoom;
            let mut graph = Graph::new();
            let id = graph.add(NodeOp::Pattern { settings: settings.clone() }, "Zoomed Pattern").unwrap();
            let node = graph.node(id).unwrap();
            let whole = render(node, request(full)).unwrap();
            let portion = render(node, request(crop)).unwrap();
            let all = &whole.raster(RASTER_CHANNEL).unwrap().pixels;
            let tile = &portion.raster(RASTER_CHANNEL).unwrap().pixels;
            for row in 0..crop.height as usize {
                for col in 0..crop.width as usize {
                    assert_eq!(all[(crop.y as usize + row) * full.width as usize + crop.x as usize + col],
                        tile[row * crop.width as usize + col], "zoom={zoom} roi ({col},{row})");
                }
            }
            originals.push(all.to_vec());
        }
        assert_ne!(originals[0], originals[2], "zoom must affect the pattern, not only output metadata");
        assert_ne!(originals[1], originals[3], "non-default zoom must change the scalar field");
    }

    #[test]
    fn zoom_affects_all_vector_modes_without_mixing_components_or_roi() {
        let full = Region { x: 0, y: 0, width: 64, height: 48 };
        let crop = Region { x: 19, y: 13, width: 21, height: 17 };
        let mut settings = PatternSettings::default();
        settings.pattern = "Fbm".into();
        settings.zoom = 2.25;
        settings.time = 17.25;
        for mode in [FieldVectorMode::Independent, FieldVectorMode::Gradient, FieldVectorMode::Curl] {
            let mut graph = Graph::new();
            let id = graph.add(NodeOp::VectorField { settings: settings.clone(), mode }, "Zoomed Vector").unwrap();
            let node = graph.node(id).unwrap();
            let whole = render(node, request(full)).unwrap();
            let portion = render(node, request(crop)).unwrap();
            let all = &whole.raster(RASTER_CHANNEL).unwrap().pixels;
            let tile = &portion.raster(RASTER_CHANNEL).unwrap().pixels;
            for row in 0..crop.height as usize {
                for col in 0..crop.width as usize {
                    assert_eq!(all[(crop.y as usize + row) * full.width as usize + crop.x as usize + col],
                        tile[row * crop.width as usize + col], "mode={mode:?} zoom=2.25 roi ({col},{row})");
                }
            }
        }
    }

    #[test]
    fn all_twenty_five_published_patterns_generate_finite_opaque_scalar_masks() {
        for (key, _name) in composition_core::available_pattern_presets() {
            let plane = scalar(&key, Region { x: 3, y: 9, width: 8, height: 7 }, 42, 12.25, None);
            assert_eq!(plane.len(), 56, "{key}");
            assert!(plane.iter().all(|pixel| {
                let rgba = pixel.straight();
                rgba.iter().all(|v| v.is_finite()) && rgba[3] == 1.0 && (0.0..=1.0).contains(&rgba[0])
                    && rgba[0] == rgba[1] && rgba[1] == rgba[2]
            }), "invalid grayscale output for {key}");
        }
    }

    #[test]
    fn vector_output_is_bitwise_equal_in_whole_frame_and_sub_roi() {
        let whole = Region { x: 0, y: 0, width: 40, height: 36 };
        let tile = Region { x: 11, y: 7, width: 12, height: 13 };
        let mut settings = PatternSettings::default();
        settings.pattern = "Fbm".into();
        settings.time = 7.25;
        for mode in [FieldVectorMode::Independent, FieldVectorMode::Gradient, FieldVectorMode::Curl] {
            let mut graph = Graph::new();
            let id = graph.add(NodeOp::VectorField { settings: settings.clone(), mode }, "Vector").unwrap();
            let source = graph.node(id).unwrap();
            let full = render(source, request(whole)).unwrap();
            let crop = render(source, request(tile)).unwrap();
            let full_pixels = &full.raster(RASTER_CHANNEL).unwrap().pixels;
            let crop_pixels = &crop.raster(RASTER_CHANNEL).unwrap().pixels;
            for y in 0..tile.height as usize {
                for x in 0..tile.width as usize {
                    let expected = full_pixels[(tile.y as usize + y) * whole.width as usize + tile.x as usize + x];
                    let found = crop_pixels[y * tile.width as usize + x];
                    assert_eq!(expected, found, "mode={mode:?} pixel=({x},{y})");
                }
            }
        }
    }

    #[test]
    fn scalar_seed_and_subframe_change_output() {
        let region = Region { x: 9, y: 11, width: 42, height: 32 };
        let name = named("perlin");
        let first = scalar(&name, region, 0, 10.0, None);
        assert_ne!(first, scalar(&name, region, 1, 10.0, None));
        assert_ne!(first, scalar(&name, region, 0, 10.25, None), "time is a fractional frame, never seconds");
    }

    #[test]
    fn all_vector_modes_keep_signed_xy_in_distinct_rgb_channels() {
        let mut settings = PatternSettings::default();
        settings.pattern = named("perlin");
        settings.seed = 9;
        settings.time = 3.25;
        for mode in [FieldVectorMode::Independent, FieldVectorMode::Gradient, FieldVectorMode::Curl] {
            let mut graph = Graph::new();
            let id = graph.add(NodeOp::VectorField { settings: settings.clone(), mode }, "XY").unwrap();
            let pixels = render(graph.node(id).unwrap(), request(Region { x: 6, y: 7, width: 32, height: 29 })).unwrap();
            let values = pixels.raster(RASTER_CHANNEL).unwrap();
            assert!(values.pixels.iter().all(|pixel| pixel.rgba[0].is_finite() && pixel.rgba[1].is_finite() && pixel.rgba[2] == 0.0 && pixel.rgba[3] == 1.0));
            assert!(values.pixels.iter().any(|pixel| (pixel.rgba[0] - pixel.rgba[1]).abs() > 1e-6), "signed X and Y cannot be collapsed into one grayscale channel");
        }
    }

    #[test]
    fn periodic_scalar_sampling_matches_upstream_period_contract() {
        let pattern = upstream_pattern(&PatternSettings::default()).unwrap();
        let mut settings = PatternSettings::default();
        settings.period = Some([32.0, 48.0]);
        let sample = sampler(&settings);
        for position in [[6.0, 9.0], [15.0, 28.0], [21.0, 4.0]] {
            let a = sample_scalar(pattern, position, &sample);
            let b = sample_scalar(pattern, [position[0] + 32.0, position[1] + 48.0], &sample);
            assert!((a - b).abs() < 1e-4, "library periodicity contract");
        }
    }

    struct TestUpstream { field: Arc<Packet>, source: Vec<Pixel> }
    impl UpstreamRequests for TestUpstream {
        fn input(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String> {
            if slot == 1 { return Ok(Arc::clone(&self.field)); }
            let mut values = Vec::new();
            for y in request.region.y..request.region.y + request.region.height {
                for x in request.region.x..request.region.x + request.region.width {
                    values.push(self.source[y as usize * 96 + x as usize]);
                }
            }
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, values)?))?;
            Ok(Arc::new(packet))
        }
        fn external(&self, _node: u64, _request: RenderRequest) -> Result<Option<Arc<Packet>>, String> { Ok(None) }
        fn input_output_description(&self, _slot: usize) -> Result<Option<OutputDescription>, String> { Ok(None) }
    }

    #[test]
    fn displacement_uses_both_signed_vector_components_without_roi_seams() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 0.0, 1.0], width: 96, height: 80 }, "Source").unwrap();
        let field = graph.add(NodeOp::vector_field_default(), "Field").unwrap();
        let displaced = graph.add(NodeOp::Displace { amount: [4.0, 7.0], border: FitBorderMode::Clamp, interpolation: InterpolationMode::NearestPoint }, "Displace").unwrap();
        graph.connect(source, displaced, 0).unwrap();
        graph.connect(field, displaced, 1).unwrap();
        let roi = Region { x: 25, y: 19, width: 11, height: 13 };
        let mut vectors = Packet::new();
        vectors.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(roi, vec![Pixel::from_straight([0.5, -1.0, 0.0, 1.0]); (roi.width * roi.height) as usize]).unwrap())).unwrap();
        let source_pixels: Vec<Pixel> = (0..80).flat_map(|y| (0..96).map(move |x| Pixel::from_straight([x as f32 / 96.0, y as f32 / 80.0, 0.0, 1.0]))).collect();
        let upstream = TestUpstream { field: Arc::new(vectors), source: source_pixels.clone() };
        let packet = displace(graph.node(displaced).unwrap(), request(roi), &upstream).unwrap();
        let px = packet.raster(RASTER_CHANNEL).unwrap().pixels[0];
        assert_eq!(px, source_pixels[12 * 96 + 27], "+2 X and -7 Y from distinct vector channels");
    }
}

#[cfg(test)]
mod pattern_transform_roi_tests {
    use super::*;
    use composition_core::{Graph, NodeOp};
    use composition_node_api::{Region, RenderRequest, RASTER_CHANNEL};

    fn render_test(settings: PatternSettings, mode: Option<FieldVectorMode>, region: Region) -> Vec<Pixel> {
        let mut graph = Graph::new();
        let op = match mode { Some(mode) => NodeOp::VectorField { settings, mode },
            None => NodeOp::Pattern { settings } };
        let node = graph.add(op, "Pattern transform").unwrap();
        let req = RenderRequest { region, frame: 12, canvas: (65, 48) };
        super::render(graph.node(node).unwrap(), req).unwrap().raster(RASTER_CHANNEL).unwrap().pixels.to_vec()
    }

    #[test]
    fn scalar_and_all_vector_modes_match_full_frame_after_zoom_rotate_offset() {
        let whole = Region { x: 0, y: 0, width: 65, height: 48 };
        let roi = Region { x: 11, y: 9, width: 16, height: 13 };
        let settings = PatternSettings { zoom: 2.25, rotate: 38.0, offset: [-2.5, 4.0],
            time: 17.25, period: Some([256.0, 128.0]), ..PatternSettings::default() };
        for mode in [None, Some(FieldVectorMode::Independent),
            Some(FieldVectorMode::Gradient), Some(FieldVectorMode::Curl)] {
            let full = render_test(settings.clone(), mode, whole);
            let partial = render_test(settings.clone(), mode, roi);
            for y in 0..roi.height as usize {
                for x in 0..roi.width as usize {
                    assert_eq!(full[(roi.y as usize + y) * whole.width as usize + roi.x as usize + x],
                        partial[y * roi.width as usize + x], "mode={mode:?} x={x} y={y}");
                }
            }
        }
    }

    #[test]
    fn rotation_and_offset_change_the_field_not_displace_amplitude() {
        let roi = Region { x: 0, y: 0, width: 32, height: 24 };
        let baseline = PatternSettings::default();
        let changed = PatternSettings { rotate: 57.0, offset: [1.5, -2.0], ..baseline.clone() };
        let a = render_test(baseline, None, roi);
        let b = render_test(changed, None, roi);
        assert_ne!(a, b);
    }
}
