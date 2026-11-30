use crate::{ContextNode, Graph, NodeId, NodeOp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn first_frame() -> i32 { 1 }
fn frame_rate() -> f32 { 24.0 }
fn stripe_rows() -> u32 { 16 }
fn workers() -> usize { 4 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderSettings {
    pub output: NodeId,
    pub width: u32,
    pub height: u32,
    #[serde(default = "first_frame")]
    pub frame: i32,
    #[serde(default = "first_frame")]
    pub first_frame: i32,
    #[serde(default = "first_frame")]
    pub last_frame: i32,
    #[serde(default = "frame_rate")]
    pub frame_rate: f32,
    #[serde(default = "stripe_rows")]
    pub stripe_rows: u32,
    #[serde(default = "workers")]
    pub workers: usize,
}

impl RenderSettings {
    pub fn for_output(output: NodeId, width: u32, height: u32) -> Self {
        Self { output, width, height, frame: 1, first_frame: 1, last_frame: 1, frame_rate: 24.0, stripe_rows: 16, workers: 4 }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.width > 32768 || self.height > 32768 {
            return Err("render dimensions must be within 1..32768".into());
        }
        if (self.width as u64) * (self.height as u64) > 67_108_864 {
            return Err("composition canvas exceeds the 67108864 pixel limit".into());
        }
        if self.first_frame > self.last_frame || self.frame < self.first_frame || self.frame > self.last_frame {
            return Err("render frame must be within an ordered frame range".into());
        }
        if !self.frame_rate.is_finite() || self.frame_rate <= 0.0 {
            return Err("frame rate must be finite and positive".into());
        }
        if self.stripe_rows == 0 || self.stripe_rows > 256 || (self.width as u64) * (self.stripe_rows as u64) > 4_194_304 {
            return Err("stripe must contain 1..256 rows and at most 4194304 pixels".into());
        }
        if self.workers == 0 || self.workers > 32 {
            return Err("worker count must be within 1..32".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreparedGraph {
    pub version: u32,
    pub graph: Graph,
    pub render: RenderSettings,
    #[serde(default)]
    pub ui: Value,
}

impl PreparedGraph {
    pub fn new(graph: Graph, render: RenderSettings) -> Result<Self, String> {
        let script = Self { version: 1, graph, render, ui: Value::Object(Default::default()) };
        script.validate()?;
        Ok(script)
    }

    pub fn context_node(&self) -> Result<ContextNode, String> {
        self.context_node_at(self.render.frame)
    }

    pub fn context_node_at(&self, render_frame: i32) -> Result<ContextNode, String> {
        if render_frame == self.render.frame {
            if let Some(context) = self.graph.context_override() { return Ok(context.clone()); }
        }
        let rate = f64::from(self.render.frame_rate);
        if !rate.is_finite() || rate <= 0.0 { return Err("Context requires a finite positive frame rate".into()); }
        let time = f64::from(render_frame);
        ContextNode::new(render_frame, time, self.graph.context_fields().clone())
    }

    pub fn with_context_node(mut self, context: ContextNode) -> Self {
        self.graph.set_context_override(context);
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 { return Err(format!("unsupported composition script version {}", self.version)); }
        self.graph.validate().map_err(|error| error.to_string())?;
        self.render.validate()?;
        if self.graph.node(self.render.output).is_none() {
            return Err(format!("composition output node {} does not exist", self.render.output));
        }
        Ok(())
    }
}

pub trait GraphInputAdapter {
    fn prepare(&self, bytes: &[u8]) -> Result<PreparedGraph, String>;
}

#[derive(Clone, Copy, Default)]
pub struct JsonGraphAdapter;

impl GraphInputAdapter for JsonGraphAdapter {
    fn prepare(&self, bytes: &[u8]) -> Result<PreparedGraph, String> {
        let data: Value = serde_json::from_slice(bytes).map_err(|error| format!("invalid composition JSON: {error}"))?;
        self.prepare_value(data)
    }
}

impl JsonGraphAdapter {
    pub fn prepare_value(&self, data: Value) -> Result<PreparedGraph, String> {
        let graph: Graph = serde_json::from_value(data.get("graph").cloned().ok_or("composition JSON must contain graph")?).map_err(|error| format!("invalid graph: {error}"))?;
        let render = if let Some(value) = data.get("render") {
            serde_json::from_value::<RenderSettings>(value.clone()).map_err(|error| format!("invalid render settings: {error}"))?
        } else if let Some(settings) = data.get("settings") {
            let output = graph.nodes().iter().find(|node| matches!(node.op, NodeOp::Viewer)).or_else(|| graph.nodes().iter().find(|node| matches!(node.op, NodeOp::Output | NodeOp::Write { .. }))).map(|node| node.id).ok_or("legacy project has no Viewer, Output or Write node; explicit render.output is required")?;
            let width = setting_u32(settings, "width")?;
            let height = setting_u32(settings, "height")?;
            let first = setting_i32(settings, "first_frame")?;
            let last = setting_i32(settings, "last_frame")?;
            let rate = settings.get("frame_rate").and_then(Value::as_f64).ok_or("legacy project has no frame_rate")? as f32;
            RenderSettings { output, width, height, frame: first, first_frame: first, last_frame: last, frame_rate: rate, stripe_rows: 16, workers: 4 }
        } else {
            return Err("composition JSON requires render settings; raw graph JSON is not an executable script".into());
        };
        let script = PreparedGraph { version: 1, graph, render, ui: data.get("ui").cloned().unwrap_or_else(|| Value::Object(Default::default())) };
        script.validate()?;
        Ok(script)
    }
}

fn setting_u32(settings: &Value, key: &str) -> Result<u32, String> {
    settings.get(key).and_then(Value::as_u64).and_then(|value| u32::try_from(value).ok()).ok_or_else(|| format!("legacy project has invalid {key}"))
}

fn setting_i32(settings: &Value, key: &str) -> Result<i32, String> {
    settings.get(key).and_then(Value::as_i64).and_then(|value| i32::try_from(value).ok()).ok_or_else(|| format!("legacy project has invalid {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContextFields;
    use serde_json::json;

    #[test]
    fn implicit_context_is_available_for_old_scripts_and_not_serialized() {
        let mut graph = Graph::new();
        let output = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let mut render = RenderSettings::for_output(output, 32, 17);
        render.frame = 13;
        render.last_frame = 30;
        let script = PreparedGraph::new(graph, render).unwrap();
        let original = serde_json::to_value(&script).unwrap();
        assert_eq!(script.context_node().unwrap().parameters(), ContextFields::from([("frame".into(), json!(13)), ("time".into(), json!(13.0))]));
        let host = ContextNode::from_json(7, 0.28125, &json!({"strength": 0.7})).unwrap();
        let execution = script.clone().with_context_node(host.clone());
        assert_eq!(execution.context_node().unwrap(), host);
        assert_eq!(execution.context_node_at(14).unwrap().frame(), 14);
        assert_eq!(execution.context_node_at(14).unwrap().time(), 14.0);
        assert_eq!(execution.context_node_at(14).unwrap().get("strength"), None);
        assert_eq!(script.context_node().unwrap().get("strength"), None);
        assert_eq!(serde_json::to_value(&execution).unwrap(), original);
        let decoded = JsonGraphAdapter.prepare_value(original).unwrap();
        assert_eq!(decoded.context_node().unwrap(), script.context_node().unwrap());
    }

    #[test]
    fn render_configuration_is_required() {
        let graph = Graph::new();
        assert!(JsonGraphAdapter.prepare_value(json!({ "graph": graph })).unwrap_err().contains("render settings"));
    }

    #[test]
    fn native_script_preserves_editor_layout() {
        let mut graph = Graph::new();
        let output = graph.add(NodeOp::Background { rgba: [0.5, 0.2, 0.3, 1.0], width: 1920, height: 1080 }, "BG").unwrap();
        let mut script = PreparedGraph::new(graph, RenderSettings::for_output(output, 32, 17)).unwrap();
        script.ui = json!({ "positions": { "1": [120.0, 60.0] }, "ports": { "42": { "output": "right" } } });
        let bytes = serde_json::to_vec(&script).unwrap();
        let decoded = JsonGraphAdapter.prepare(&bytes).unwrap();
        assert_eq!(decoded.render.width, 32);
        assert_eq!(decoded.ui, script.ui);
    }

    #[test]
    fn existing_gui_project_adapts_to_executable_graph() {
        let mut graph = Graph::new();
        let output = graph.add(NodeOp::Viewer, "Viewer1").unwrap();
        let document = json!({ "version": 1, "settings": { "width": 320, "height": 240, "first_frame": 1, "last_frame": 12, "frame_rate": 24.0 }, "graph": graph, "ui": { "positions": { "1": [10, 20] } } });
        let prepared = JsonGraphAdapter.prepare_value(document).unwrap();
        assert_eq!(prepared.render.output, output);
        assert_eq!(prepared.render.last_frame, 12);
        assert_eq!(prepared.ui["positions"]["1"], json!([10, 20]));
    }

    #[test]
    fn invalid_output_and_frame_are_rejected() {
        let graph = Graph::new();
        let mut render = RenderSettings::for_output(7, 640, 360);
        assert!(PreparedGraph::new(graph.clone(), render.clone()).unwrap_err().contains("output node"));
        render.last_frame = 12;
        render.frame = 13;
        assert!(PreparedGraph::new(graph, render).unwrap_err().contains("frame"));
    }
}
