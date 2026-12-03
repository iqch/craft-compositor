use serde::{Deserialize, Serialize};

/// Stable serialized identifier plus user-facing upstream display label.
/// Never save `Pattern::ALL` indices in graphs: the external library may add presets.
pub fn available_pattern_presets() -> Vec<(String, &'static str)> {
    craft_patterns::Pattern::ALL.iter().map(|pattern| (format!("{pattern:?}"), pattern.name())).collect()
}

pub fn find_pattern(name: &str) -> Option<craft_patterns::Pattern> {
    craft_patterns::Pattern::ALL.iter().copied().find(|pattern| {
        format!("{pattern:?}").eq_ignore_ascii_case(name) || pattern.name().eq_ignore_ascii_case(name)
    })
}

fn default_pattern_name() -> String { "Perlin".into() }
fn default_frequency() -> f32 { 0.02 }
fn default_zoom() -> f32 { 1.0 }
fn default_octaves() -> u8 { 4 }
fn default_lacunarity() -> f32 { 2.0 }
fn default_gain() -> f32 { 0.5 }
fn default_pixel_scale() -> f32 { 1.0 }
fn default_field_width() -> u32 { 1920 }
fn default_field_height() -> u32 { 1080 }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FieldVectorMode {
    #[default]
    Independent,
    Gradient,
    Curl,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternSettings {
    pub pattern: String,
    pub seed: u32,
    pub frequency: f32,
    /// Spatial zoom of the pattern (larger values make features larger).
    /// Added in Craft Patterns 0.2.0; serde(default) keeps existing graphs unchanged.
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    pub octaves: u8,
    pub lacunarity: f32,
    pub gain: f32,
    pub pixel_scale: f32,
    pub period: Option<[f32; 2]>,
    pub time: f32,
    pub width: u32,
    pub height: u32,
}

impl Default for PatternSettings {
    fn default() -> Self {
        Self { pattern: default_pattern_name(), seed: 0, frequency: default_frequency(), zoom: default_zoom(),
            octaves: default_octaves(), lacunarity: default_lacunarity(), gain: default_gain(),
            pixel_scale: default_pixel_scale(), period: None, time: 0.0,
            width: default_field_width(), height: default_field_height() }
    }
}

impl PatternSettings {
    pub fn validate(&self) -> Result<(), String> {
        if find_pattern(&self.pattern).is_none() {
            return Err(format!("unknown craft-patterns identifier: {}", self.pattern));
        }
        if self.width == 0 || self.height == 0 || self.width > 32768 || self.height > 32768 {
            return Err("field output dimensions must be 1..32768".into());
        }
        if !self.frequency.is_finite() || !(0.000001..=1000.0).contains(&self.frequency)
            || !self.zoom.is_finite() || !(0.001..=1000.0).contains(&self.zoom)
            || !(1..=12).contains(&self.octaves)
            || !self.lacunarity.is_finite() || !(1.0..=8.0).contains(&self.lacunarity)
            || !self.gain.is_finite() || !(0.0..=1.0).contains(&self.gain)
            || !self.pixel_scale.is_finite() || !(0.000001..=1024.0).contains(&self.pixel_scale)
            || !self.time.is_finite() {
            return Err("invalid Craft Patterns frequency, zoom, octaves, lacunarity, gain, pixel scale or time".into());
        }
        if let Some(period) = self.period {
            if period.iter().any(|value| !value.is_finite() || !(0.000001..=1000000.0).contains(value)) {
                return Err("period must contain two finite positive field-coordinate lengths".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_patterns_are_validated_without_vendoring_any_math() {
        let settings = PatternSettings::default();
        settings.validate().expect("Perlin exists in published Craft Patterns API");
        assert!(PatternSettings { frequency: 0.0, ..settings.clone() }.validate().is_err());
        assert!(PatternSettings { pattern: "unpublished".into(), ..settings.clone() }.validate().is_err());
        assert_eq!(available_pattern_presets().len(), 25);
        assert!(find_pattern("CellularSecond").is_some());
        assert!(find_pattern("Cellular F2").is_some());
        assert!(PatternSettings { period: Some([0.0, 32.0]), ..settings }.validate().is_err());
    }

    #[test]
    fn pattern_zoom_defaults_for_legacy_graphs_and_serializes_explicitly() {
        let legacy = serde_json::json!({"pattern":"Fbm","frequency":0.02,"seed":9,"time":17.25});
        let original: PatternSettings = serde_json::from_value(legacy).expect("old settings without zoom");
        assert_eq!(original.zoom, 1.0);
        assert_eq!(PatternSettings::default().zoom, 1.0);
        assert!(original.validate().is_ok());
        let edited = PatternSettings { zoom: 2.25, ..original };
        let serialized = serde_json::to_value(&edited).expect("serialize zoom");
        assert_eq!(serialized["zoom"], serde_json::json!(2.25));
        assert_eq!(serde_json::from_value::<PatternSettings>(serialized).expect("restore zoom"), edited);
        assert!(PatternSettings { zoom: 0.0, ..edited.clone() }.validate().is_err());
        assert!(PatternSettings { zoom: f32::INFINITY, ..edited.clone() }.validate().is_err());
        assert!(PatternSettings { zoom: 1001.0, ..edited }.validate().is_err());
    }
}

