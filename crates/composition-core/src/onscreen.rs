#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum OnscreenControlKind {
    Checkbox,
    Color,
    Slider { min: f32, max: f32 },
    Dropdown { options: Vec<String> },
    Point,
    Area,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnscreenGizmoLayer {
    Below,
    Above,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnscreenGizmoShape {
    Crosshair,
    Circle,
    Rectangle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnscreenGizmo {
    pub shape: OnscreenGizmoShape,
    pub layer: OnscreenGizmoLayer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OnscreenControl {
    pub parameter: String,
    pub label: String,
    pub kind: OnscreenControlKind,
    pub default_position: Option<[f32; 2]>,
    pub gizmo: Option<OnscreenGizmo>,
}


pub fn ofx_hidden_parameters(description: &str) -> BTreeSet<String> {
	let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(description) else { return BTreeSet::new(); };
	fields.into_iter().filter_map(|(name, definition)| definition.as_str().is_some_and(|marker| marker.eq_ignore_ascii_case("hidden")).then_some(name)).collect()
}

pub fn parse_ofx_controls(description: &str, parameters: &BTreeMap<String, Value>) -> Result<Vec<OnscreenControl>, String> {
    if description.trim().is_empty() { return Ok(Vec::new()); }
    if description.len() > 65536 { return Err("OFX controls description exceeds 64 KiB".into()); }
    let parsed: Value = serde_json::from_str(description).map_err(|error| format!("invalid OFX controls JSON: {error}"))?;
    let fields = parsed.as_object().ok_or("OFX controls description must be a JSON object")?;
    if fields.len() > 512 { return Err("OFX controls description exceeds 512 entries".into()); }
    let mut controls = Vec::new();
    for (name, definition) in fields {
        if definition.is_null() || definition.as_str() == Some("") || definition.as_str().is_some_and(|marker| marker.eq_ignore_ascii_case("hidden")) { continue; }
        let value = parameters.get(name).ok_or_else(|| format!("OFX parameter '{name}' is not loaded"))?;
        let (kind, arguments) = if let Some(kind) = definition.as_str() {
            (kind, None)
        } else {
            let items = definition.as_array().ok_or_else(|| format!("'{name}' must be a control name or [kind, arguments]"))?;
            let kind = items.first().and_then(Value::as_str).ok_or_else(|| format!("'{name}' has no control name"))?;
            if items.len() != 2 { return Err(format!("'{name}' requires [kind, arguments]")); }
            (kind, items.get(1))
        };
        let kind = match kind.to_ascii_lowercase().as_str() {
            "slider" => {
                if !value.is_number() { return Err(format!("'{name}' slider requires a numeric parameter")); }
                let (min, max) = if let Some(arguments) = arguments {
                    let range = arguments.as_array().filter(|range| range.len() == 2).ok_or_else(|| format!("'{name}' slider range must be [min, max]"))?;
                    let min = range[0].as_f64().ok_or_else(|| format!("'{name}' has an invalid minimum"))?;
                    let max = range[1].as_f64().ok_or_else(|| format!("'{name}' has an invalid maximum"))?;
                    (min, max)
                } else { (0.0, 1.0) };
                if !min.is_finite() || !max.is_finite() || min >= max || min < f32::MIN as f64 || max > f32::MAX as f64 { return Err(format!("'{name}' slider range must contain finite increasing values")); }
                OnscreenControlKind::Slider { min: min as f32, max: max as f32 }
            }
            "point" => {
                if !value.as_array().is_some_and(|items| items.len() == 2 && items.iter().all(|item| item.as_f64().is_some_and(f64::is_finite))) { return Err(format!("'{name}' point requires two numeric coordinates")); }
                OnscreenControlKind::Point
            }
            "toggle" | "checkbox" => {
                if !value.is_boolean() { return Err(format!("'{name}' toggle requires a boolean parameter")); }
                OnscreenControlKind::Checkbox
            }
            "dropdown" => {
                let options = arguments.and_then(Value::as_array).ok_or_else(|| format!("'{name}' dropdown requires an option list"))?;
                let options = options.iter().map(|item| item.as_str().map(str::to_owned).ok_or_else(|| format!("'{name}' dropdown options must be strings"))).collect::<Result<Vec<_>, _>>()?;
                if options.is_empty() { return Err(format!("'{name}' dropdown needs at least one option")); }
                if !value.is_string() { return Err(format!("'{name}' dropdown requires a string parameter")); }
                OnscreenControlKind::Dropdown { options }
            }
            "color" => {
                if !value.as_array().is_some_and(|items| (items.len() == 3 || items.len() == 4) && items.iter().all(|item| item.as_f64().is_some_and(f64::is_finite))) { return Err(format!("'{name}' color requires three or four numeric channels")); }
                OnscreenControlKind::Color
            }
            "area" => {
                if !value.as_array().is_some_and(|items| items.len() == 4 && items.iter().all(|item| item.as_f64().is_some_and(f64::is_finite))) { return Err(format!("'{name}' area requires [x0, y0, x1, y1]")); }
                OnscreenControlKind::Area
            }
            other => return Err(format!("'{name}' has unsupported control kind '{other}'")),
        };
        let default_position = if matches!(&kind, OnscreenControlKind::Point | OnscreenControlKind::Area) { None } else { Some([0.12, (0.12 + 0.07 * controls.len() as f32).min(0.88)]) };
        controls.push(OnscreenControl { parameter: name.clone(), label: name.replace('_', " "), kind, default_position, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) });
    }
    Ok(controls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ofx_layout_builds_controls_from_parameter_values() {
        let values = BTreeMap::from([("amount".into(), json!(0.4)), ("center".into(), json!([50.0, 80.0])), ("use_template".into(), json!(true))]);
        let spec = r#"{ "amount":["slider",[0,1]], "center":"point", "use_template":"toggle" }"#;
        let controls = parse_ofx_controls(spec, &values).unwrap();
        assert_eq!(controls.len(), 3);
        assert!(matches!(&controls[0].kind, OnscreenControlKind::Slider { min: 0.0, max: 1.0 }));
        assert!(matches!(&controls[1].kind, OnscreenControlKind::Point));
        assert!(matches!(&controls[2].kind, OnscreenControlKind::Checkbox));
        assert_eq!(controls[0].parameter, "amount");
    }

    #[test]
    fn ofx_layout_color_accepts_rgb_and_rgba() {
        let values = BTreeMap::from([("tint".into(), json!([0.2, 0.5, 0.9])), ("overlay".into(), json!([0.3, 0.4, 0.5, 0.6]))]);
        let controls = parse_ofx_controls(r#"{"tint":"color","overlay":"color"}"#, &values).unwrap();
        assert_eq!(controls.len(), 2);
        assert!(controls.iter().all(|control| matches!(&control.kind, OnscreenControlKind::Color)));
        assert!(controls.iter().all(|control| control.default_position.is_some()));
        assert!(parse_ofx_controls(r#"{"tint":"color"}"#, &BTreeMap::from([("tint".into(), json!([1.0, 0.5]))])).is_err());
    }

    #[test]
    fn ofx_layout_hidden_parameters_are_not_onscreen_and_are_not_removed() {
        let values = BTreeMap::from([("amount".into(), json!(452.4)), ("matte".into(), json!(true)), ("openmp".into(), json!(false)), ("vpixel".into(), json!(1))]);
        let spec = r#"{"amount":["slider",[-780,780]],"matte":"hidden","openmp":"hidden","vpixel":"HIDDEN","obsolete":"hidden"}"#;
        let controls = parse_ofx_controls(spec, &values).unwrap();
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].parameter, "amount");
        assert_eq!(ofx_hidden_parameters(spec), BTreeSet::from(["matte".into(), "openmp".into(), "vpixel".into(), "obsolete".into()]));
        assert_eq!(values["matte"], json!(true));
        assert_eq!(values["openmp"], json!(false));
        assert_eq!(values["vpixel"], json!(1));
        assert!(ofx_hidden_parameters("{ invalid json").is_empty());
    }

    #[test]
    fn ofx_layout_ignores_unassigned_controls_and_reports_invalid_types() {
        let values = BTreeMap::from([("amount".into(), json!(0.4)), ("center".into(), json!([1.0, 2.0]))]);
        assert!(parse_ofx_controls(r#"{"amount":"","center":null}"#, &values).unwrap().is_empty());
        assert!(parse_ofx_controls(r#"{"amount":"point"}"#, &values).unwrap_err().contains("two numeric"));
        assert!(parse_ofx_controls(r#"{"typo":"point"}"#, &values).unwrap_err().contains("not loaded"));
    }
}
