use crate::{ChannelMathMode, MaskChannel, MergeOperation, NodeOp, Pixel};

fn signed_pow(value: f32, exponent: f32) -> f32 {
    value.signum() * value.abs().powf(exponent)
}

fn blend(original: Pixel, processed: Pixel, mix: f32) -> Pixel {
    Pixel { rgba: std::array::from_fn(|channel| original.rgba[channel] * (1.0 - mix) + processed.rgba[channel] * mix) }
}

/// Mask values are sampled from the second raster input in source (linear) space.
/// If the mask input is disconnected its value is 1, preserving unmasked behavior.
pub fn mask_value(pixel: Pixel, channel: MaskChannel, inverted: bool) -> f32 {
    let rgba = pixel.straight();
    let value = match channel {
        MaskChannel::Luma => rgba[0] * 0.2126 + rgba[1] * 0.7152 + rgba[2] * 0.0722,
        MaskChannel::Red => rgba[0],
        MaskChannel::Green => rgba[1],
        MaskChannel::Blue => rgba[2],
        MaskChannel::Alpha => pixel.rgba[3],
    };
    let value = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
    if inverted { 1.0 - value } else { value }
}

pub fn grade_pixel(pixel: Pixel, operation: &NodeOp) -> Pixel { grade_pixel_masked(pixel, operation, 1.0) }

pub fn grade_pixel_masked(pixel: Pixel, operation: &NodeOp, mask: f32) -> Pixel {
    let NodeOp::Grade { black_point, white_point, lift, gain, multiply, offset, gamma, clamp_black, clamp_white, mix, .. } = operation else { unreachable!() };
    let mut straight = pixel.straight();
    for channel in 0..3 {
        let span = white_point[channel] - black_point[channel];
        let factor = if span.abs() > 1e-6 { multiply[channel] * (gain[channel] - lift[channel]) / span } else { 0.0 };
        let base = offset[channel] + lift[channel] + factor * (straight[channel] - black_point[channel]);
        let corrected = signed_pow(base, 1.0 / gamma[channel]);
        straight[channel] = if *clamp_black && *clamp_white { corrected.clamp(0.0, 1.0) } else if *clamp_black { corrected.max(0.0) } else if *clamp_white { corrected.min(1.0) } else { corrected };
    }
    blend(pixel, Pixel::from_straight(straight), *mix * mask.clamp(0.0, 1.0))
}

pub fn color_correct_pixel(pixel: Pixel, operation: &NodeOp) -> Pixel { color_correct_pixel_masked(pixel, operation, 1.0) }

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn color_correct_pixel_masked(pixel: Pixel, operation: &NodeOp, mask: f32) -> Pixel {
    let NodeOp::ColorCorrect { saturation, contrast, gamma, gain, offset, mix, pivot, temperature, tint,
        shadows, midtones, highlights, shadows_saturation, midtones_saturation, highlights_saturation, .. } = operation else { unreachable!() };
    let mut straight = pixel.straight();
    // Zonal weights use SOURCE luminance so correction does not change its own mask.
    let source_luma = straight[0] * 0.2126 + straight[1] * 0.7152 + straight[2] * 0.0722;
    let shadow = 1.0 - smoothstep(0.12, 0.50, source_luma);
    let highlight = smoothstep(0.48, 0.88, source_luma);
    let middle = (1.0 - shadow - highlight).max(0.0);
    let zone_saturation = shadow * shadows_saturation + middle * midtones_saturation + highlight * highlights_saturation;
    let luma = source_luma;
    // Master saturation and zonal saturation remain independent. The working RGB
    // is scene-linear; no clamp is imposed on HDR or negative color values.
    for channel in 0..3 { straight[channel] = luma + (straight[channel] - luma) * *saturation * zone_saturation; }
    let balance = [1.0 + *temperature * 0.25 - *tint * 0.08,
        1.0 + *tint * 0.16,
        1.0 - *temperature * 0.25 - *tint * 0.08];
    for channel in 0..3 {
        let contrasted = *pivot * signed_pow(straight[channel] / *pivot, *contrast);
        let tonal_gain = shadow * shadows[channel] + middle * midtones[channel] + highlight * highlights[channel];
        straight[channel] = (signed_pow(contrasted, 1.0 / *gamma) * *gain + *offset) * balance[channel] * tonal_gain;
    }
    blend(pixel, Pixel::from_straight(straight), *mix * mask.clamp(0.0, 1.0))
}

pub fn raster_mix_pixel(a: Pixel, b: Pixel, mix: f32, mask: f32) -> Pixel {
    blend(a, b, (mix * mask).clamp(0.0, 1.0))
}

pub fn channel_math_pixel(a: Pixel, b: Pixel, modes: [ChannelMathMode; 4], mask: f32) -> Pixel {
    let first = a.straight();
    let second = b.straight();
    let mut rgba = std::array::from_fn(|index| match modes[index] {
        ChannelMathMode::A => first[index],
        ChannelMathMode::B => second[index],
        ChannelMathMode::Add => first[index] + second[index],
        ChannelMathMode::Multiply => first[index] * second[index],
    });
    rgba[3] = rgba[3].clamp(0.0, 1.0);
    blend(a, Pixel::from_straight(rgba), mask.clamp(0.0, 1.0))
}

pub fn merge_pixel(foreground: Pixel, background: Pixel, operation: MergeOperation, mix: f32) -> Pixel {
    if operation == MergeOperation::Transient { return foreground; }
    let a = foreground.rgba[3].clamp(0.0, 1.0);
    let b = background.rgba[3].clamp(0.0, 1.0);
    let composite = if operation == MergeOperation::Multiply {
        Pixel { rgba: std::array::from_fn(|channel| if channel == 3 { a * b } else { foreground.rgba[channel] * background.rgba[channel] }) }
    } else if operation == MergeOperation::OnTop {
        let over_alpha = b + a * (1.0 - b);
        let scale = if over_alpha > 0.0 { a / over_alpha } else { 0.0 };
        Pixel { rgba: std::array::from_fn(|channel| if channel == 3 { a } else { (background.rgba[channel] + foreground.rgba[channel] * (1.0 - b)) * scale }) }
    } else if operation == MergeOperation::Plus {
        Pixel { rgba: std::array::from_fn(|channel| if channel == 3 { (a + b).min(1.0) } else { foreground.rgba[channel] + background.rgba[channel] }) }
    } else {
        let mut out = [0.0; 4];
        out[3] = a + b * (1.0 - a);
        for (channel, value) in out.iter_mut().enumerate().take(3) {
            let ca = if a > 0.0 { foreground.rgba[channel] / a } else { 0.0 };
            let cb = if b > 0.0 { background.rgba[channel] / b } else { 0.0 };
            let combined = match operation {
                MergeOperation::Over | MergeOperation::OnTop | MergeOperation::Transient | MergeOperation::Plus => ca,
                MergeOperation::Behind => cb,
                MergeOperation::Multiply => ca * cb,
                MergeOperation::Screen => ca + cb - ca * cb,
                MergeOperation::Difference => (ca - cb).abs(),
            };
            *value = (1.0 - b) * foreground.rgba[channel] + (1.0 - a) * background.rgba[channel] + a * b * combined;
        }
        Pixel { rgba: out }
    };
    blend(if operation == MergeOperation::OnTop { foreground } else { background }, composite, mix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_grade_and_color_correct_preserve_rgba() {
        let pixel = Pixel::from_straight([0.35, 0.42, 0.6, 0.4]);
        let grade = grade_pixel(pixel, &NodeOp::grade_default());
        let color = color_correct_pixel(pixel, &NodeOp::color_correct_default());
        for index in 0..4 {
            assert!((grade.rgba[index] - pixel.rgba[index]).abs() < 0.00001);
            assert!((color.rgba[index] - pixel.rgba[index]).abs() < 0.00001);
        }
    }

    #[test]
    fn color_correct_zones_are_soft_and_temperature_and_pivot_are_live() {
        let mut op = NodeOp::color_correct_default();
        if let NodeOp::ColorCorrect { shadows, highlights, .. } = &mut op {
            shadows[0] = 2.0;
            highlights[2] = 2.0;
        }
        let dark = Pixel::from_straight([0.1, 0.1, 0.1, 0.5]);
        let light = Pixel::from_straight([0.9, 0.9, 0.9, 0.5]);
        let dark_out = color_correct_pixel(dark, &op).straight();
        let light_out = color_correct_pixel(light, &op).straight();
        assert!(dark_out[0] > dark_out[2] && light_out[2] > light_out[0]);
        if let NodeOp::ColorCorrect { temperature, tint, pivot, contrast, .. } = &mut op {
            *temperature = 0.5;
            *tint = -0.2;
            *contrast = 1.2;
            *pivot = 0.18;
        }
        let changed = color_correct_pixel(Pixel::from_straight([0.25, 0.35, 0.4, 0.6]), &op);
        assert!(changed.rgba.iter().all(|component| component.is_finite()));
        assert_eq!(changed.rgba[3], 0.6);
        // The mask is applied to the complete correction, including zonal controls.
        let input = Pixel::from_straight([0.25, 0.35, 0.4, 0.6]);
        assert_eq!(color_correct_pixel_masked(input, &op, 0.0).rgba, input.rgba);
    }

    #[test]
    fn raster_mix_interpolates_premultiplied_rgb_and_alpha() {
        let a = Pixel::from_straight([1.0, 0.0, 0.0, 0.25]);
        let b = Pixel::from_straight([0.0, 0.0, 1.0, 0.75]);
        assert_eq!(raster_mix_pixel(a, b, 0.0, 1.0).rgba, a.rgba);
        assert_eq!(raster_mix_pixel(a, b, 1.0, 1.0).rgba, b.rgba);
        assert_eq!(raster_mix_pixel(a, b, 1.0, 0.0).rgba, a.rgba);
        assert_eq!(raster_mix_pixel(a, b, 1.0, 0.5).rgba, [0.125, 0.0, 0.375, 0.5]);
        assert_eq!(raster_mix_pixel(a, b, 0.5, 0.5).rgba, [0.1875, 0.0, 0.1875, 0.375]);
    }

    #[test]
    fn mask_channels_use_straight_linear_color_and_alpha() {
        let mask = Pixel::from_straight([0.6, 0.2, 0.9, 0.4]);
        assert!((mask_value(mask, MaskChannel::Red, false) - 0.6).abs() < 0.00001);
        assert!((mask_value(mask, MaskChannel::Green, false) - 0.2).abs() < 0.00001);
        assert!((mask_value(mask, MaskChannel::Blue, false) - 0.9).abs() < 0.00001);
        assert!((mask_value(mask, MaskChannel::Alpha, false) - 0.4).abs() < 0.00001);
        assert!((mask_value(mask, MaskChannel::Luma, false) - (0.6 * 0.2126 + 0.2 * 0.7152 + 0.9 * 0.0722)).abs() < 0.00001);
        assert!((mask_value(mask, MaskChannel::Red, true) - 0.4).abs() < 0.00001);
        let hdr = Pixel::from_straight([3.0, -1.0, 0.0, 1.0]);
        assert_eq!(mask_value(hdr, MaskChannel::Red, false), 1.0);
        assert_eq!(mask_value(hdr, MaskChannel::Green, false), 0.0);
    }

    #[test]
    fn grade_and_color_correct_blend_with_mask_without_changing_alpha() {
        let input = Pixel::from_straight([0.2, 0.5, 0.8, 0.25]);
        let mut grade = NodeOp::grade_default();
        if let NodeOp::Grade { offset, .. } = &mut grade { *offset = [0.25; 3]; }
        let mut color = NodeOp::color_correct_default();
        if let NodeOp::ColorCorrect { gain, .. } = &mut color { *gain = 2.0; }
        for op in [&grade, &color] {
            let original = input.rgba;
            let unmasked = match op { NodeOp::Grade { .. } => grade_pixel(input, op), _ => color_correct_pixel(input, op) };
            let zero = match op { NodeOp::Grade { .. } => grade_pixel_masked(input, op, 0.0), _ => color_correct_pixel_masked(input, op, 0.0) };
            let half = match op { NodeOp::Grade { .. } => grade_pixel_masked(input, op, 0.5), _ => color_correct_pixel_masked(input, op, 0.5) };
            assert_eq!(zero.rgba, original);
            assert_eq!(unmasked.rgba[3], original[3]);
            assert_eq!(half.rgba[3], original[3]);
            for index in 0..3 {
                assert!((half.rgba[index] - (unmasked.rgba[index] + original[index]) * 0.5).abs() < 0.000001);
            }
        }
    }

    #[test]
    fn merge_and_mix_keep_transparent_over_and_background() {
        let a = Pixel::from_straight([1.0, 0.0, 0.0, 0.5]);
        let b = Pixel::from_straight([0.0, 0.0, 1.0, 1.0]);
        let result = merge_pixel(a, b, MergeOperation::Over, 1.0);
        assert!((result.rgba[0] - 0.5).abs() < 0.00001);
        assert!((result.rgba[2] - 0.5).abs() < 0.00001);
        assert_eq!(merge_pixel(a, b, MergeOperation::Over, 0.0).rgba, b.rgba);
    }
}

#[cfg(test)]
mod behind_tests {
    use super::*;
    #[test]
    fn behind_places_b_over_a_but_mix_zero_returns_b() {
        let a = Pixel::from_straight([1.0, 0.0, 0.0, 1.0]);
        let b = Pixel::from_straight([0.0, 0.0, 1.0, 0.5]);
        assert_eq!(merge_pixel(a, b, MergeOperation::Behind, 1.0).rgba, [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(merge_pixel(a, b, MergeOperation::Behind, 0.0).rgba, b.rgba);
        let legacy: NodeOp = serde_json::from_str(r#"{"kind":"merge","operation":"over","mix":1.0}"#).unwrap();
        assert!(matches!(legacy, NodeOp::Merge { swap: false, .. }));
    }
}

#[cfg(test)]
mod channel_math_and_merge_tests {
    use super::*;

    fn near(left: f32, right: f32) { assert!((left - right).abs() < 0.00001, "{left} != {right}"); }

    #[test]
    fn multiply_products_alpha_and_preserves_premultiplication() {
        let a = Pixel::from_straight([0.8, 0.3, 0.6, 0.25]);
        let b = Pixel::from_straight([0.4, 0.5, 0.2, 0.5]);
        let out = merge_pixel(a, b, MergeOperation::Multiply, 1.0);
        near(out.rgba[3], 0.125);
        near(out.rgba[0], 0.04);
        near(out.straight()[0], 0.32);
        near(merge_pixel(a, b, MergeOperation::Multiply, 0.0).rgba[3], 0.5);
    }

    #[test]
    fn on_top_places_b_above_a_but_keeps_a_alpha() {
        let a = Pixel::from_straight([1.0, 0.0, 0.0, 0.5]);
        let b = Pixel::from_straight([0.0, 0.0, 1.0, 1.0]);
        let out = merge_pixel(a, b, MergeOperation::OnTop, 1.0);
        near(out.rgba[3], 0.5);
        near(out.rgba[0], 0.0);
        near(out.rgba[2], 0.5);
        near(merge_pixel(Pixel::from_straight([0.0; 4]), b, MergeOperation::OnTop, 1.0).rgba[3], 0.0);
        near(merge_pixel(a, b, MergeOperation::Over, 1.0).rgba[3], 1.0);
    }

    #[test]
    fn on_top_uses_a_as_matte_and_mix_base() {
        let a = Pixel::from_straight([1.0, 0.0, 0.0, 0.5]);
        let b = Pixel::from_straight([0.0, 0.0, 1.0, 0.25]);
        let out = merge_pixel(a, b, MergeOperation::OnTop, 1.0);
        near(out.rgba[3], 0.5);
        near(out.rgba[0], 0.3);
        near(out.rgba[2], 0.2);
        assert_eq!(merge_pixel(a, b, MergeOperation::OnTop, 0.0).rgba, a.rgba);
        let mid = merge_pixel(a, b, MergeOperation::OnTop, 0.5);
        near(mid.rgba[3], a.rgba[3]);
        near(mid.rgba[0], 0.4);
        near(mid.rgba[2], 0.1);
        assert_eq!(merge_pixel(a, Pixel::from_straight([0.0; 4]), MergeOperation::OnTop, 1.0).rgba, a.rgba);
        assert_eq!(merge_pixel(Pixel::from_straight([0.0; 4]), b, MergeOperation::OnTop, 0.5).rgba, [0.0; 4]);
    }

    #[test]
    fn on_top_opaque_b_replaces_color_inside_a_mask() {
        let a = Pixel::from_straight([0.8, 0.1, 0.2, 0.65]);
        let b = Pixel::from_straight([0.1, 0.9, 0.6, 1.0]);
        let out = merge_pixel(a, b, MergeOperation::OnTop, 1.0);
        near(out.rgba[3], 0.65);
        for channel in 0..3 { near(out.straight()[channel], b.straight()[channel]); }
    }

    #[test]
    fn channel_math_modes_apply_per_component_and_mask_blends_with_a() {
        let a = Pixel::from_straight([0.2, 0.4, 0.6, 0.5]);
        let b = Pixel::from_straight([0.3, 0.8, 0.5, 0.25]);
        let modes = [ChannelMathMode::A, ChannelMathMode::B, ChannelMathMode::Add, ChannelMathMode::Multiply];
        let calculated = channel_math_pixel(a, b, modes, 1.0);
        near(calculated.rgba[3], 0.125);
        near(calculated.straight()[0], 0.2);
        near(calculated.straight()[1], 0.8);
        near(calculated.straight()[2], 1.1);
        assert_eq!(channel_math_pixel(a, b, modes, 0.0).rgba, a.rgba);
        let midpoint = channel_math_pixel(a, b, modes, 0.5);
        for i in 0..4 { near(midpoint.rgba[i], (a.rgba[i] + calculated.rgba[i]) * 0.5); }
    }
}
