use crate::{MergeOperation, NodeOp, Pixel};

fn signed_pow(value: f32, exponent: f32) -> f32 {
    value.signum() * value.abs().powf(exponent)
}

fn blend(original: Pixel, processed: Pixel, mix: f32) -> Pixel {
    Pixel { rgba: std::array::from_fn(|channel| original.rgba[channel] * (1.0 - mix) + processed.rgba[channel] * mix) }
}

pub fn grade_pixel(pixel: Pixel, operation: &NodeOp) -> Pixel {
    let NodeOp::Grade { black_point, white_point, lift, gain, multiply, offset, gamma, clamp_black, clamp_white, mix } = operation else { unreachable!() };
    let mut straight = pixel.straight();
    for channel in 0..3 {
        let span = white_point[channel] - black_point[channel];
        let factor = if span.abs() > 1e-6 { multiply[channel] * (gain[channel] - lift[channel]) / span } else { 0.0 };
        let base = offset[channel] + lift[channel] + factor * (straight[channel] - black_point[channel]);
        let corrected = if base >= 0.0 { base.powf(1.0 / gamma[channel]) } else { base };
        straight[channel] = if *clamp_black && *clamp_white { corrected.clamp(0.0, 1.0) } else if *clamp_black { corrected.max(0.0) } else if *clamp_white { corrected.min(1.0) } else { corrected };
    }
    blend(pixel, Pixel::from_straight(straight), *mix)
}

pub fn color_correct_pixel(pixel: Pixel, operation: &NodeOp) -> Pixel {
    let NodeOp::ColorCorrect { saturation, contrast, gamma, gain, offset, mix } = operation else { unreachable!() };
    let mut straight = pixel.straight();
    let luma = straight[0] * 0.2126 + straight[1] * 0.7152 + straight[2] * 0.0722;
    for channel in 0..3 {
        let saturated = luma + (straight[channel] - luma) * *saturation;
        let contrasted = 0.18 * signed_pow(saturated / 0.18, *contrast);
        straight[channel] = signed_pow(contrasted, 1.0 / *gamma) * *gain + *offset;
    }
    blend(pixel, Pixel::from_straight(straight), *mix)
}

pub fn merge_pixel(foreground: Pixel, background: Pixel, operation: MergeOperation, mix: f32) -> Pixel {
    let a = foreground.rgba[3].clamp(0.0, 1.0);
    let b = background.rgba[3].clamp(0.0, 1.0);
    let composite = if operation == MergeOperation::Plus {
        Pixel { rgba: std::array::from_fn(|channel| if channel == 3 { (a + b).min(1.0) } else { foreground.rgba[channel] + background.rgba[channel] }) }
    } else {
        let mut out = [0.0; 4];
        out[3] = a + b * (1.0 - a);
        for (channel, value) in out.iter_mut().enumerate().take(3) {
            let ca = if a > 0.0 { foreground.rgba[channel] / a } else { 0.0 };
            let cb = if b > 0.0 { background.rgba[channel] / b } else { 0.0 };
            let combined = match operation {
                MergeOperation::Over | MergeOperation::Plus => ca,
                MergeOperation::Behind => cb,
                MergeOperation::Multiply => ca * cb,
                MergeOperation::Screen => ca + cb - ca * cb,
                MergeOperation::Difference => (ca - cb).abs(),
            };
            *value = (1.0 - b) * foreground.rgba[channel] + (1.0 - a) * background.rgba[channel] + a * b * combined;
        }
        Pixel { rgba: out }
    };
    blend(background, composite, mix)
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
