use serde_json::Value;
use std::collections::BTreeMap;

pub type ContextFields = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub struct ContextNode {
    frame: i32,
    time: f64,
    fields: ContextFields,
}

impl ContextNode {
    pub const NAME: &'static str = "Context";

    pub fn new(frame: i32, time: f64, fields: ContextFields) -> Result<Self, String> {
        if !time.is_finite() {
            return Err("Context.time must be finite".into());
        }
        if serde_json::to_vec(&fields).map_err(|e| e.to_string())?.len() > 1024 * 1024 { return Err("Context exceeds 1 MiB".into()); }
        for name in fields.keys() {
            if matches!(name.as_str(), "frame" | "time") {
                return Err(format!("Context.{name} is reserved by the host"));
            }
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err("Context parameter name must be nonempty and contain no control characters".into());
            }
        }
        Ok(Self { frame, time, fields })
    }

    pub fn from_json(frame: i32, time: f64, value: &Value) -> Result<Self, String> {
        let object = value.as_object().ok_or("Context fields must be a JSON object")?;
        Self::new(frame, time, object.iter().map(|(key, value)| (key.clone(), value.clone())).collect())
    }

    pub fn name(&self) -> &'static str { Self::NAME }
    pub fn frame(&self) -> i32 { self.frame }
    pub fn time(&self) -> f64 { self.time }
    pub fn fields(&self) -> &ContextFields { &self.fields }

    pub fn get(&self, name: &str) -> Option<Value> {
        match name {
            "frame" => Some(Value::from(self.frame)),
            "time" => Some(Value::from(self.time)),
            _ => self.fields.get(name).cloned(),
        }
    }

    pub fn parameters(&self) -> ContextFields {
        let mut result = self.fields.clone();
        result.insert("frame".into(), Value::from(self.frame));
        result.insert("time".into(), Value::from(self.time));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn context_preserves_types_and_nested_json() {
        let node = ContextNode::from_json(12, 0.475, &json!({"amount": 0.8, "label": "shot", "enabled": true, "color": [1, 0, 0, 1], "meta": {"note": null}})).unwrap();
        assert_eq!(node.name(), "Context");
        assert_eq!(node.get("frame"), Some(json!(12)));
        assert!(node.get("frame").unwrap().is_i64());
        assert_eq!(node.get("time"), Some(json!(0.475)));
        assert!(node.get("time").unwrap().is_f64());
        assert_eq!(node.get("meta"), Some(json!({"note": null})));
        assert_eq!(node.parameters().len(), 7);
        assert_eq!(node.get("missing"), None);
    }

    #[test]
    fn rejects_bad_host_fields() {
        for input in [json!({"frame": 1}), json!({"time": 0.0}), json!({"": true}), json!([1, 2]), Value::Null] {
            assert!(ContextNode::from_json(1, 0.0, &input).is_err());
        }
        assert!(ContextNode::new(1, f64::NAN, ContextFields::new()).is_err());
        assert!(ContextNode::new(1, f64::INFINITY, ContextFields::new()).is_err());
    }
}
