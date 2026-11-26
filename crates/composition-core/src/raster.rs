#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleFormat {
    Unsigned8,
    Unsigned10,
    Unsigned12,
    Unsigned16,
    Float16,
    Float32,
    Float64,
}

impl SampleFormat {
    pub fn bits_per_component(self) -> u8 {
        match self {
            Self::Unsigned8 => 8,
            Self::Unsigned10 => 10,
            Self::Unsigned12 => 12,
            Self::Unsigned16 | Self::Float16 => 16,
            Self::Float32 => 32,
            Self::Float64 => 64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    None,
    Straight,
    Premultiplied,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RasterFormat {
    pub dimensions: Option<[u32; 2]>,
    pub components: Vec<String>,
    pub sample_format: SampleFormat,
    pub source_sample_format: Option<SampleFormat>,
    pub alpha_mode: AlphaMode,
    pub pixel_aspect_ratio: Option<f32>,
    pub color_space: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RasterInfo {
    pub format: RasterFormat,
    pub channel_count: u16,
    #[serde(default)]
    pub ndc_bounds: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_bounds: Option<[u32; 4]>,
}

impl RasterInfo {
    pub fn new(mut format: RasterFormat, dimensions: [u32; 2]) -> Result<Self, String> {
        format.dimensions = Some(dimensions);
        if format.pixel_aspect_ratio.is_none() { format.pixel_aspect_ratio = Some(1.0); }
        format.validate()?;
        let channel_count = u16::try_from(format.components.len()).map_err(|_| "raster channel count exceeds u16")?;
        Ok(Self { format, channel_count, ndc_bounds: None, crop_bounds: None })
    }

    pub fn validate(&self) -> Result<(), String> {
        self.format.validate()?;
        if self.format.dimensions.is_none() { return Err("raster info requires dimensions".into()); }
        if usize::from(self.channel_count) != self.format.components.len() { return Err("raster info channel count mismatch".into()); }
        if let Some([left, top, right, bottom]) = self.crop_bounds {
            let [width, height] = self.format.dimensions.ok_or("crop requires raster dimensions")?;
            if left >= right || top >= bottom || right > width || bottom > height {
                return Err("invalid crop bounds for raster canvas".into());
            }
        }
        if let Some([left, bottom, right, top]) = self.ndc_bounds {
            if ![left, bottom, right, top].iter().all(|value| value.is_finite()) || right <= left || top <= bottom {
                return Err("invalid NDC bounds".into());
            }
        }
        Ok(())
    }
}

impl RasterFormat {
    pub fn rgba32f(dimensions: Option<[u32; 2]>) -> Self {
        Self {
            dimensions,
            components: vec!["R".into(), "G".into(), "B".into(), "A".into()],
            sample_format: SampleFormat::Float32,
            source_sample_format: None,
            alpha_mode: AlphaMode::Premultiplied,
            pixel_aspect_ratio: None,
            color_space: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if matches!(self.dimensions, Some([0, _] | [_, 0])) {
            return Err("raster dimensions must be positive".into());
        }
        if self.components.is_empty() || self.components.iter().any(|name| name.is_empty()) {
            return Err("raster component names must be nonempty".into());
        }
        let mut unique = std::collections::HashSet::new();
        if self.components.iter().any(|name| !unique.insert(name)) {
            return Err("raster component names must be unique".into());
        }
        if let Some(aspect) = self.pixel_aspect_ratio {
            if !aspect.is_finite() || aspect <= 0.0 {
                return Err("pixel aspect ratio must be finite and positive".into());
            }
        }
        Ok(())
    }
}


#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn crop_bounds_are_half_open_and_backward_compatible() {
        let mut info = RasterInfo::new(RasterFormat::rgba32f(Some([6, 4])), [6, 4]).unwrap();
        assert_eq!(info.crop_bounds, None);
        info.crop_bounds = Some([1, 1, 4, 3]);
        info.validate().unwrap();
        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value["crop_bounds"], serde_json::json!([1, 1, 4, 3]));
        assert_eq!(serde_json::from_value::<RasterInfo>(value.clone()).unwrap(), info);
        let mut legacy = value;
        legacy.as_object_mut().unwrap().remove("crop_bounds");
        assert!(serde_json::from_value::<RasterInfo>(legacy).unwrap().crop_bounds.is_none());
        info.crop_bounds = Some([1, 1, 7, 3]);
        assert!(info.validate().is_err());
        info.crop_bounds = Some([2, 1, 2, 3]);
        assert!(info.validate().is_err());
    }
}
