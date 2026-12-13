use crate::{ContextNode, Graph, NodeId, NodeOp, override_operation, parameter_fields};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveExtrapolation { #[default] Constant, Slope }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimSpline {
    pub name: String,
    pub color: [u8; 3],
    pub points: Vec<[f64; 2]>,
    #[serde(default)] pub pre: CurveExtrapolation,
    #[serde(default)] pub post: CurveExtrapolation,
}

impl Default for AnimSpline {
    fn default() -> Self { Self { name: "value".into(), color: [100, 210, 170], points: vec![[0.0, 0.0], [1.0, 1.0]], pre: CurveExtrapolation::Constant, post: CurveExtrapolation::Constant } }
}

impl AnimSpline {
    pub fn valid(&self) -> bool {
        !self.name.trim().is_empty() && self.name != "time" && self.name != "splines" && !self.name.contains(['.', '[', ']', '$']) && !self.points.is_empty() && self.points.len() <= 8192 && self.points.iter().flatten().all(|v| v.is_finite()) && self.points.windows(2).all(|p| p[0][0] < p[1][0])
    }
    fn slope(&self, index: usize) -> f64 {
        let a = self.points[index.saturating_sub(1)];
        let b = self.points[(index + 1).min(self.points.len() - 1)];
        if b[0] == a[0] { 0.0 } else { (b[1] - a[1]) / (b[0] - a[0]) }
    }
    pub fn evaluate(&self, x: f64) -> f64 {
        if self.points.is_empty() || !x.is_finite() { return 0.0; }
        let n = self.points.len();
        let first = self.points[0];
        let last = self.points[n - 1];
        let result = if x <= first[0] { first[1] + if self.pre == CurveExtrapolation::Slope { (x - first[0]) * self.slope(0) } else { 0.0 } }
        else if x >= last[0] { last[1] + if self.post == CurveExtrapolation::Slope { (x - last[0]) * self.slope(n - 1) } else { 0.0 } }
        else {
            let i = self.points.partition_point(|p| p[0] < x).saturating_sub(1);
            let a = self.points[i]; let b = self.points[i+1];
            let dx = b[0] - a[0]; let t = (x-a[0])/dx; let t2 = t*t; let t3 = t2*t;
            (2.0*t3-3.0*t2+1.0)*a[1] + (t3-2.0*t2+t)*dx*self.slope(i) + (-2.0*t3+3.0*t2)*b[1] + (t3-t2)*dx*self.slope(i+1)
        };
        if result.is_finite() { result } else { 0.0 }
    }
}

pub fn bindable(value: &Value) -> bool {
    match value { Value::Bool(_) | Value::Number(_) | Value::String(_) => true, Value::Array(a) => a.iter().all(bindable), _ => false }
}

fn zero(value: &Value) -> Value {
    match value {
        Value::Bool(_) => Value::Bool(false),
        Value::Number(n) if n.is_f64() => Value::from(0.0),
        Value::Number(_) => Value::from(0),
        Value::String(_) => Value::String(String::new()),
        Value::Array(a) => Value::Array(a.iter().map(zero).collect()),
        _ => Value::Null,
    }
}

fn numeric(value: &Value) -> Option<f64> { value.as_f64().or_else(|| value.as_bool().map(|b| if b { 1.0 } else { 0.0 })).filter(|n| n.is_finite()) }

// The binding text is part of the graph's serialized wire format. A comma is
// only a component separator for an array destination, never for a scalar one.
fn leaf_count(value: &Value) -> usize {
	match value { Value::Array(items) => items.iter().map(leaf_count).sum(), _ => 1 }
}

fn assemble_components<'a>(target: &Value, sources: &mut impl Iterator<Item = &'a Value>) -> Option<Value> {
	match target {
		Value::Array(items) => Some(Value::Array(items.iter().map(|item| assemble_components(item, sources)).collect::<Option<Vec<_>>>()?)),
		_ => coerce_parameter(sources.next()?, target),
	}
}

// Prefer the actual semantic component names, never force 4-component colors
// into positional x/y/z/w binding. Both long and short channel names are valid.
fn color_parameter(operation: &NodeOp, parameter: &str, count: usize) -> bool {
	if count != 3 && count != 4 { return false; }
	if let NodeOp::Ofx { parameter_layout, .. } = operation {
		if let Some(metadata) = parameter_layout.iter().find(|entry| entry.name == parameter) {
			return matches!(metadata.parameter_type.as_str(), "OfxParamTypeRGB" | "OfxParamTypeRGBA");
		}
	}
	if matches!(operation, NodeOp::Grade { .. }) && matches!(parameter, "black_point" | "white_point" | "lift" | "gain" | "multiply" | "offset" | "gamma") { return true; }
	let lower = parameter.to_ascii_lowercase();
	lower.contains("color") || lower.contains("colour") || lower.contains("rgba") || lower.contains("rgb") || lower.contains("fill") || lower.contains("stroke") || lower.contains("tint") || lower.contains("matte")
}

fn component_aliases(count: usize, index: usize, color: bool) -> Vec<String> {
	let channels = [["red", "r"], ["green", "g"], ["blue", "b"], ["alpha", "a"]];
	let cartesian = ["x", "y", "z", "w"];
	let rectangle = ["left", "top", "right", "bottom"];
	let mut names = Vec::new();
	if color && (count == 3 || count == 4) { return channels[index].iter().map(|name| name.to_string()).collect(); }
	if count <= 4 { names.push(cartesian[index].to_string()); }
	if count == 4 { names.push(rectangle[index].to_string()); }
	if count == 2 { names.push(["u", "v"][index].to_string()); }
	if count == 2 { names.push(["width", "height"][index].to_string()); }
	if count > 4 { names.push(format!("component_{index}")); names.push(format!("c{index}")); }
	names
}


pub fn coerce_parameter(source: &Value, target: &Value) -> Option<Value> {
    match target {
        Value::Bool(_) => Some(Value::Bool(numeric(source)? != 0.0)),
        Value::Number(n) if n.is_f64() => Some(Value::from(numeric(source)?)),
        Value::Number(n) => {
            if n.is_u64() && !n.is_i64() { return Some(Value::from(source.as_u64().or_else(|| { let x = numeric(source)?.trunc(); (x >= 0.0 && x < u64::MAX as f64).then_some(x as u64) })?)); }
            if let Some(i) = source.as_i64() { return Some(Value::from(i)); }
            let x = numeric(source)?.trunc();
            if x < i64::MIN as f64 || x >= i64::MAX as f64 { return None; }
            Some(Value::from(x as i64))
        }
        Value::String(_) => source.as_str().map(|s| Value::String(s.to_owned())),
        Value::Array(a) => {
            let input = source.as_array()?;
            if a.len() != input.len() { return None; }
            Some(Value::Array(input.iter().zip(a).map(|(s,t)| coerce_parameter(s,t)).collect::<Option<Vec<_>>>()?))
        }
        _ => None,
    }
}

fn context_child(value: &Value, path: &str) -> Option<Value> {
    if path.is_empty() { return Some(value.clone()); }
    if let Some(suffix) = path.strip_prefix('[') {
        let (index, rest) = suffix.split_once(']')?;
        let index = index.parse::<usize>().ok()?;
        return context_child(value.as_array()?.get(index)?, rest);
    }
    let suffix = path.strip_prefix('.')?;
    if let Value::Object(fields) = value {
        if let Some(exact) = fields.get(suffix) { return Some(exact.clone()); }
        for (at, separator) in suffix.char_indices().rev() {
            if separator != '.' && separator != '[' { continue; }
            if let Some(child) = fields.get(&suffix[..at]) { return context_child(child, &suffix[at..]); }
        }
        return None;
    }
    let position = match suffix { "x" | "red" | "r" => 0, "y" | "green" | "g" => 1, "z" | "blue" | "b" => 2, "w" | "alpha" | "a" => 3, _ => return None };
    value.as_array()?.get(position).cloned()
}

pub fn context_value(context: &ContextNode, path: &str) -> Option<Value> {
    if let Some(exact) = context.get(path) { return Some(exact); }
    for (at, separator) in path.char_indices().rev() {
        if separator != '.' && separator != '[' { continue; }
        if let Some(value) = context.get(&path[..at]) { return context_child(&value, &path[at..]); }
    }
    None
}

struct Resolver<'a> {
    graph: &'a Graph,
    frame: i32,
    context: &'a ContextNode,
    active: HashSet<(NodeId, String)>,
    cache: BTreeMap<(NodeId, String), Option<Value>>,
    profile: bool,
    timings: Vec<(NodeId, u128)>,
}

impl Resolver<'_> {
    fn reference(&mut self, reference: &str) -> Option<Value> {
        if let Some(field) = reference.strip_prefix('$') { return context_value(self.context, field); }
        let (name, parameter) = reference.rsplit_once('.')?;
        let mut matches = self.graph.nodes().iter().filter(|n| n.name == name);
        let id = matches.next()?.id;
        if matches.next().is_some() { return None; }
        self.resolve(id, parameter)
    }
    fn composite_binding(&mut self, expression: &str, template: &Value, color: bool) -> Option<Value> {
		let parts: Vec<_> = expression.split(',').map(str::trim).collect();
		let count = leaf_count(template);
		if parts.len() > 1 {
			if parts.len() != count || parts.iter().any(|part| part.is_empty()) { return None; }
			let values: Vec<Value> = parts.iter().map(|part| self.reference(part)).collect::<Option<_>>()?;
			let mut iter = values.iter();
			return assemble_components(template, &mut iter);
		}
		if expression.is_empty() { return None; }
		if !expression.starts_with('$') && !expression.contains('.') {
			let mut matches = self.graph.nodes().iter().filter(|node| node.name == expression);
			let source = matches.next()?.id;
			if matches.next().is_some() { return None; }
			let mut values = Vec::with_capacity(count);
			for index in 0..count {
				let value = component_aliases(count, index, color).iter().find_map(|name| self.resolve(source, name))?;
				values.push(value);
			}
			return assemble_components(template, &mut values.iter());
		}
		coerce_parameter(&self.reference(expression)?, template)
    }
    fn resolve(&mut self, id: NodeId, name: &str) -> Option<Value> {
        let key = (id, name.to_owned());
        if let Some(value) = self.cache.get(&key) { return value.clone(); }
        if self.active.len() >= 128 || !self.active.insert(key.clone()) { return None; }
        let result = self.resolve_inner(id, name);
        self.active.remove(&key);
        self.cache.insert(key, result.clone());
        result
    }
    fn resolve_inner(&mut self, id: NodeId, name: &str) -> Option<Value> {
        let node = self.graph.node(id)?;
        if let NodeOp::AnimCurve { splines, .. } = &node.op {
            if let Some(spline) = splines.iter().find(|s| s.name == name).cloned() {
                let time = self.resolve(id, "time").and_then(|v| numeric(&v))?;
                let start=self.profile.then(std::time::Instant::now);
                let value=spline.evaluate(time);
                if let Some(start)=start { self.timings.push((id,start.elapsed().as_nanos())); }
                return Some(Value::from(value));
            }
        }
        let raw = node.parameter_values_at(self.frame).remove(name)?;
        let binding = node.bindings.get(name).cloned();
        if let Some(binding) = binding.filter(|s| !s.is_empty()) {
            if raw.is_array() { let color = color_parameter(&node.op, name, leaf_count(&raw)); return self.composite_binding(&binding, &raw, color); }
            return coerce_parameter(&self.reference(&binding)?, &raw);
        }
        Some(raw)
    }
}

impl Graph {
    pub fn has_bindings(&self) -> bool {
        self.nodes().iter().any(|n| !n.bindings.is_empty() || matches!(&n.op, NodeOp::Container { content, .. } if Graph::from_container_content(content).is_ok_and(|g| g.has_bindings())))
    }

    pub fn resolved_reader_snapshot(&self, frame: i32, context: &ContextNode) -> Result<Self, String> {
        let mut result = self.clone();
        result.set_context_override(context.clone());
        for node in self.nodes() {
            if matches!(node.op, NodeOp::Read { .. }) && !node.bindings.is_empty() {
                result.set_op(node.id, self.resolved_operation(node.id, frame, context)?).map_err(|e| e.to_string())?;
            }
        }
        Ok(result)
    }

    pub fn resolved_parameter(&self, id: NodeId, name: &str, frame: i32, context: &ContextNode) -> Option<Value> {
        let node = self.node(id)?;
        let raw = node.parameter_values_at(frame).remove(name).or_else(|| match &node.op { NodeOp::AnimCurve { splines, .. } if splines.iter().any(|s| s.name == name) => Some(Value::from(0.0)), _ => None })?;
        let mut resolver = Resolver { graph: self, frame, context, active: HashSet::new(), cache: BTreeMap::new(), profile:false, timings:Vec::new() };
        Some(resolver.resolve(id, name).unwrap_or_else(|| zero(&raw)))
    }

    pub fn resolved_operation(&self, id: NodeId, frame: i32, context: &ContextNode) -> Result<NodeOp, String> {
        self.resolve_operation_impl(id,frame,context,false).map(|(operation,_)|operation)
    }

    /// Report actual spline evaluations, including bindings without raster ports.
    pub fn resolved_operation_profiled(&self,id:NodeId,frame:i32,context:&ContextNode)->Result<(NodeOp,Vec<(NodeId,u128)>),String> {
        self.resolve_operation_impl(id,frame,context,true)
    }

    fn resolve_operation_impl(&self,id:NodeId,frame:i32,context:&ContextNode,profile:bool)->Result<(NodeOp,Vec<(NodeId,u128)>),String> {
        let node = self.node(id).ok_or_else(|| format!("missing node {id}"))?;
        let operation = node.operation_at(frame);
        if node.bindings.is_empty() { return Ok((operation,Vec::new())); }
        let fields = parameter_fields(&operation);
        let mut resolver = Resolver { graph: self, frame, context, active: HashSet::new(), cache: BTreeMap::new(), profile, timings:Vec::new() };
        let mut values = BTreeMap::new();
        for name in node.bindings.keys() {
            let Some(raw) = fields.get(name) else { continue; };
            if !bindable(raw) { continue; }
            values.insert(name.clone(), resolver.resolve(id, name).unwrap_or_else(|| zero(raw)));
        }
        let mut applied = BTreeMap::new();
        for (name, value) in values {
            let candidate = BTreeMap::from([(name.clone(), value.clone())]);
            let value = if override_operation(&operation, &candidate).is_ok() { value } else { zero(&fields[&name]) };
            applied.insert(name, value);
        }
        let resolved = override_operation(&operation, &applied).map_err(|e| format!("node {} binding: {e}", node.name))?;
        resolved.validate().map_err(|e| format!("node {} resolved parameters: {e}", node.name))?;
        Ok((resolved,resolver.timings))
    }
}


/// A temporary bound-parameter override used only in a render snapshot.
/// It never alters the serialized graph or the source animation curve.
impl Graph {
    pub fn preview_bound_tweak(&self, destination: NodeId, parameter: &str, value: &Value, frame: i32) -> Result<Self, String> {
        let source = self.node(destination).ok_or("tweak target node is missing")?;
        if !source.bindings.get(parameter).is_some_and(|b| !b.trim().is_empty()) { return Err("parameter is not bound".into()); }
        let template = source.parameter_values_at(frame).get(parameter).cloned().ok_or("tweak target parameter is missing")?;
        if !bindable(&template) { return Err("parameter is not tweakable".into()); }
        let typed = coerce_parameter(value, &template).ok_or("tweak value is incompatible with destination parameter")?;
        let operation = override_operation(&source.operation_at(frame), &BTreeMap::from([(parameter.to_owned(), typed)]))?;
        let mut graph = self.clone();
        graph.set_op(destination, operation).map_err(|error| error.to_string())?;
        graph.set_binding(destination, parameter, "").map_err(|error| error.to_string())?;
        if let Some(node) = graph.nodes.iter_mut().find(|node| node.id == destination) { node.animation.remove(parameter); }
        Ok(graph)
    }

    /// Insert or replace current-time keys on each source AnimCurve spline.
    /// Validates everything on a private graph clone, so partial updates do not escape.
    pub fn key_bound_parameter(&mut self, destination: NodeId, parameter: &str, value: &Value, time: f64) -> Result<usize, String> {
        if !time.is_finite() { return Err("key time must be finite".into()); }
        let target = self.node(destination).ok_or("bound destination node not found")?;
        let expression = target.bindings.get(parameter).filter(|s| !s.trim().is_empty()).ok_or("parameter is not bound")?.trim();
        let template = parameter_fields(&target.op).get(parameter).cloned().ok_or("bound parameter does not exist")?;
        if !bindable(&template) { return Err("bound parameter is not keyable".into()); }
        let checked = coerce_parameter(value, &template).ok_or("edited value does not match the parameter type or shape")?;
        fn flatten(value: &Value, result: &mut Vec<f64>) -> Result<(), String> {
            if let Value::Array(items) = value {
                for item in items { flatten(item, result)?; }
            } else {
                result.push(numeric(value).ok_or("curve keys require numeric or boolean components")?);
            }
            Ok(())
        }
        let mut values = Vec::new();
        flatten(&checked, &mut values)?;
        if values.is_empty() { return Err("bound value has no components".into()); }
        let references: Vec<(String, String)> = if expression.contains(',') {
            let parts: Vec<_> = expression.split(',').map(str::trim).collect();
            if parts.len() != values.len() || parts.iter().any(|part| part.is_empty()) { return Err("binding list length does not match parameter components".into()); }
            parts.into_iter().map(|part| {
                let (node, spline) = part.rsplit_once('.').ok_or("component binding must be Node.spline")?;
                if node.is_empty() || spline.is_empty() { return Err("component binding must be Node.spline".into()); }
                Ok((node.to_owned(), spline.to_owned()))
            }).collect::<Result<_, String>>()?
        } else if let Some((node, spline)) = expression.rsplit_once('.') {
            if values.len() != 1 || node.is_empty() || spline.is_empty() { return Err("multicomponent keys require a component list or a source AnimCurve node name".into()); }
            vec![(node.to_owned(), spline.to_owned())]
        } else {
            if expression.starts_with('$') { return Err("external context binding is not a writable AnimCurve".into()); }
            let matching = self.nodes().iter().filter(|node| node.name == expression).collect::<Vec<_>>();
            if matching.len() != 1 { return Err("binding source node is missing or ambiguous".into()); }
            let NodeOp::AnimCurve { splines, .. } = &matching[0].op else { return Err("binding source is not an AnimCurve node".into()); };
            let color = color_parameter(&target.op, parameter, values.len());
            let mut refs = Vec::new();
            for index in 0..values.len() {
                let names = component_aliases(values.len(), index, color);
                let candidates: Vec<_> = splines.iter().filter(|spline| names.iter().any(|name| name == &spline.name)).collect();
                if candidates.len() != 1 { return Err(format!("source requires exactly one spline alias for component {}", index + 1)); }
                refs.push((expression.to_owned(), candidates[0].name.clone()));
            }
            refs
        };
        let mut next = self.clone();
        let count = values.len();
        for ((node_name, spline_name), new_value) in references.into_iter().zip(values) {
            let sources = next.nodes().iter().filter(|node| node.name == node_name).collect::<Vec<_>>();
            if sources.len() != 1 { return Err(format!("source node '{node_name}' is missing or ambiguous")); }
            let source_id = sources[0].id;
            let mut operation = sources[0].op.clone();
            let NodeOp::AnimCurve { splines, .. } = &mut operation else { return Err(format!("source '{node_name}' is not an AnimCurve node")); };
            let spline = splines.iter_mut().find(|spline| spline.name == spline_name).ok_or_else(|| format!("source spline '{node_name}.{spline_name}' does not exist"))?;
            let index = spline.points.partition_point(|point| point[0] < time);
            if spline.points.get(index).is_some_and(|point| point[0] == time) { spline.points[index][1] = new_value; }
            else {
                if spline.points.len() >= 8192 { return Err(format!("spline '{node_name}.{spline_name}' reached its key limit")); }
                spline.points.insert(index, [time, new_value]);
            }
            next.set_op(source_id, operation).map_err(|error| error.to_string())?;
        }
        next.validate().map_err(|error| error.to_string())?;
        *self = next;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn nested_geometry_context_bindings() {
        let context = ContextNode::from_json(20, 20.5, &json!({
            "geometry:points": {"L2.Hand": [31.0, 42.0]},
            "geometry:frames": {"Hand": [[1.0, 0.0, 31.0], [0.0, 1.0, 42.0], [0.0, 0.0, 1.0]]},
        })).unwrap();
        assert_eq!(super::context_value(&context, "geometry:points.L2.Hand.x"), Some(json!(31.0)));
        assert_eq!(super::context_value(&context, "geometry:points.L2.Hand[1]"), Some(json!(42.0)));
        assert_eq!(super::context_value(&context, "geometry:frames.Hand[0][2]"), Some(json!(31.0)));
    }

    #[test]
    fn key_bound_parameter_writes_source_splines_atomically() {
        use serde_json::json;
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::AnimCurve { time: 1.0, splines: vec![
            AnimSpline { name: "red".into(), ..Default::default() },
            AnimSpline { name: "g".into(), ..Default::default() },
            AnimSpline { name: "blue".into(), ..Default::default() },
            AnimSpline { name: "a".into(), ..Default::default() },
        ] }, "Channels").unwrap();
        let dest = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 2, height: 2 }, "Background").unwrap();
        graph.set_binding(dest, "rgba", "Channels").unwrap();
        assert_eq!(graph.key_bound_parameter(dest, "rgba", &json!([0.1, 0.2, 0.3, 0.4]), 9.0).unwrap(), 4);
        let NodeOp::AnimCurve { splines, .. } = &graph.node(source).unwrap().op else { panic!("AnimCurve expected"); };
        assert_eq!(splines.iter().map(|s| s.points.iter().find(|p| p[0] == 9.0).unwrap()[1]).collect::<Vec<_>>(), vec![0.1, 0.2, 0.3, 0.4]);
        assert_eq!(graph.key_bound_parameter(dest, "rgba", &json!([0.7, 0.8, 0.9, 1.0]), 9.0).unwrap(), 4);
        let NodeOp::AnimCurve { splines, .. } = &graph.node(source).unwrap().op else { panic!("AnimCurve expected"); };
        assert_eq!(splines[0].points.iter().filter(|p| p[0] == 9.0).count(), 1);
        assert_eq!(splines[0].points.iter().find(|p| p[0] == 9.0).unwrap()[1], 0.7);
        assert!(graph.key_bound_parameter(dest, "rgba", &json!([1.0, 2.0]), 10.0).is_err());
        assert!(graph.key_bound_parameter(dest, "rgba", &json!([0.1, 0.2, 0.3, 0.4]), f64::NAN).is_err());
        assert_eq!(graph.node(dest).unwrap().bindings["rgba"], "Channels");
    }

    #[test]
    fn key_bound_parameter_explicit_component_list_and_rejection() {
        use serde_json::json;
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::AnimCurve { time: 0.0, splines: vec![AnimSpline::default()] }, "X").unwrap();
        let b = graph.add(NodeOp::AnimCurve { time: 0.0, splines: vec![AnimSpline::default()] }, "Y").unwrap();
        let dest = graph.add(NodeOp::Ofx { plugin_identifier: "unit-test".into(), plugin_path: "unit-test.ofx".into(), inputs: 1, input_names: vec![], parameter_layout: vec![], parameters: std::collections::BTreeMap::from([("point".into(), json!([0.0, 0.0]))]), controls_description: String::new() }, "Point").unwrap();
        graph.set_binding(dest, "point", "X.value, Y.value").unwrap();
        let param = "point";
        assert_eq!(graph.key_bound_parameter(dest, param, &json!([4.0, 5.0]), 3.0).unwrap(), 2);
        assert_eq!(match &graph.node(a).unwrap().op { NodeOp::AnimCurve { splines, .. } => splines[0].evaluate(3.0), _ => 0.0 }, 4.0);
        assert_eq!(match &graph.node(b).unwrap().op { NodeOp::AnimCurve { splines, .. } => splines[0].evaluate(3.0), _ => 0.0 }, 5.0);
    }

    #[test]
    fn temporary_tweak_is_render_only_and_key_commit_is_atomic() {
        use serde_json::json;
        let mut graph = Graph::new();
        let curve = graph.add(NodeOp::AnimCurve { time: 0.0, splines: vec![AnimSpline::default()] }, "Curve").unwrap();
        let backdrop = graph.add(NodeOp::Exposure { stops: 0.0 }, "Exposure").unwrap();
        graph.set_binding(backdrop, "stops", "Curve.value").unwrap();
        let original = serde_json::to_string(&graph).unwrap();
        let preview = graph.preview_bound_tweak(backdrop, "stops", &json!(1.5), 12).unwrap();
        assert_eq!(serde_json::to_string(&graph).unwrap(), original);
        assert_eq!(preview.node(backdrop).unwrap().bindings.get("stops"), None);
        assert!(matches!(preview.node(backdrop).unwrap().op, NodeOp::Exposure { stops } if stops == 1.5));
        assert_eq!(graph.key_bound_parameter(backdrop, "stops", &json!(2.5), 12.0).unwrap(), 1);
        let NodeOp::AnimCurve { splines, .. } = &graph.node(curve).unwrap().op else { panic!("curve missing"); };
        assert_eq!(splines[0].evaluate(12.0), 2.5);
        let before = serde_json::to_string(&graph).unwrap();
        assert!(graph.key_bound_parameter(backdrop, "stops", &json!("wrong"), 13.0).is_err());
        assert_eq!(serde_json::to_string(&graph).unwrap(), before);
    }

    #[test]
    fn multi_component_key_supports_mixed_color_aliases() {
        use serde_json::json;
        let mut graph = Graph::new();
        let channels = graph.add(NodeOp::AnimCurve { time: 0.0, splines: vec![
            AnimSpline { name: "red".into(), ..Default::default() },
            AnimSpline { name: "g".into(), ..Default::default() },
            AnimSpline { name: "blue".into(), ..Default::default() },
            AnimSpline { name: "a".into(), ..Default::default() },
        ]}, "Channels").unwrap();
        let bg = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 2, height: 2 }, "BG").unwrap();
        graph.set_binding(bg, "rgba", "Channels").unwrap();
        assert_eq!(graph.key_bound_parameter(bg, "rgba", &json!([0.1,0.2,0.3,0.4]), 5.0).unwrap(), 4);
        assert_eq!(graph.key_bound_parameter(bg, "rgba", &json!([0.7,0.8,0.9,1.0]), 5.0).unwrap(), 4);
        let NodeOp::AnimCurve { splines, .. } = &graph.node(channels).unwrap().op else { panic!("curve missing"); };
        assert_eq!(splines.iter().map(|spline| spline.points.iter().filter(|point| point[0] == 5.0).count()).collect::<Vec<_>>(), vec![1; 4]);
        assert_eq!(splines[0].evaluate(5.0), 0.7);
    }

    #[test]
    fn components_and_numeric_bool() {
        let context = ContextNode::from_json(4, 0.25, &json!({"center":[12.5,0,2,3],"enabled":true,"label":"shot"})).unwrap();
        assert_eq!(context_value(&context,"center[0]"), context_value(&context,"center.x"));
        assert_eq!(context_value(&context,"center.w"),Some(json!(3)));
        assert_eq!(context_value(&context,"center[4]"),None);
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Exposure{stops:0.0},"A").unwrap();
        let b = graph.add(NodeOp::Exposure{stops:0.0},"B").unwrap();
        let c = graph.add(NodeOp::grade_default(),"Grade").unwrap();
        graph.set_binding(a,"stops","$enabled").unwrap();
        graph.set_binding(b,"stops","A.stops").unwrap();
        graph.set_binding(c,"clamp_black","$center.y").unwrap();
        assert_eq!(graph.resolved_parameter(b,"stops",4,&context),Some(json!(1.0)));
        assert_eq!(graph.resolved_parameter(c,"clamp_black",4,&context),Some(json!(false)));
        graph.set_binding(a,"stops","B.stops").unwrap();
        assert_eq!(graph.resolved_parameter(b,"stops",4,&context),Some(json!(0.0)));
        assert!(graph.rename(a,"$bad").is_err());
    }
    #[test]
    fn bindings_roundtrip_and_missing_values_are_typed() {
        let mut graph = Graph::new();
        graph.set_context_fields(ContextNode::from_json(1, 0.0, &json!({"center":[0.2,0.4],"words":["one","two"],"ints":[4,5]})).unwrap().fields().clone()).unwrap();
        let exp = graph.add(NodeOp::Exposure { stops: 1.0 }, "Exposure").unwrap();
        let grade = graph.add(NodeOp::grade_default(), "Grade").unwrap();
        graph.set_binding(exp, "stops", "$missing").unwrap();
        graph.set_binding(grade, "clamp_black", "Exposure.stops").unwrap();
        let copy: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        let context = ContextNode::new(1, 0.0, copy.context_fields().clone()).unwrap();
        assert_eq!(copy.resolved_parameter(exp,"stops",1,&context),Some(json!(0.0)));
        assert_eq!(copy.resolved_parameter(grade,"clamp_black",1,&context),Some(json!(false)));
        assert_eq!(context_value(&context,"words[1]"),Some(json!("two")));
        assert_eq!(context_value(&context,"ints[0]"),Some(json!(4)));
        assert_eq!(context_value(&context,"center.y"),Some(json!(0.4)));
        assert_eq!(copy.node(exp).unwrap().parameter_values_at(1)["stops"],json!(1.0));
    }
    #[test]
    fn spline_outputs_follow_bound_time_and_extrapolate() {
        let mut spline = AnimSpline::default();
        spline.points = vec![[2.0,4.0],[4.0,8.0]];
        spline.post = CurveExtrapolation::Slope;
        assert_eq!(spline.evaluate(1.0),4.0);
        assert_eq!(spline.evaluate(5.0),10.0);
        let mut graph = Graph::new();
        let curve = graph.add(NodeOp::AnimCurve{time:0.0,splines:vec![spline]},"Curve").unwrap();
        let a = graph.add(NodeOp::Exposure{stops:0.0},"Exposure").unwrap();
        graph.set_binding(a,"stops","Curve.value").unwrap();
        let context = ContextNode::from_json(5,3.0,&json!({})).unwrap();
        assert_eq!(graph.resolved_parameter(a,"stops",5,&context),Some(json!(6.0)));
        assert_eq!(graph.node(curve).unwrap().bindings["time"],"$time");
        assert!(graph.node(curve).unwrap().outputs.is_empty());
    }
    #[test]
    fn color_component_bindings_accept_long_and_short_aliases() {
		let mut graph = Graph::new();
		let mut channels = Vec::new();
		for (name, value) in [("red", 0.1), ("g", 0.2), ("blue", 0.3), ("a", 0.75)] {
			channels.push(AnimSpline { name: name.into(), points: vec![[0.0, value]], ..Default::default() });
		}
		let source = graph.add(NodeOp::AnimCurve { time: 0.0, splines: channels }, "Channels").unwrap();
		let shape = graph.add(NodeOp::shape_default(), "Shape").unwrap();
		let context = ContextNode::from_json(1, 0.0, &json!({})).unwrap();
		graph.set_binding(shape, "rgba", "Channels").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "rgba", 1, &context), Some(json!([0.1, 0.2, 0.3, 0.75])));
		graph.set_binding(shape, "rgba", "Channels.red, Channels.g, Channels.blue, Channels.a").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "rgba", 1, &context), Some(json!([0.1, 0.2, 0.3, 0.75])));
		graph.set_binding(shape, "rgba", "Channels.red, Channels.g").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "rgba", 1, &context), Some(json!([0.0, 0.0, 0.0, 0.0])));
		assert!(graph.node(source).is_some());
    }

    #[test]
    fn vector_components_resolve_independently_and_whole_array_still_works() {
		let mut graph = Graph::new();
		let points = vec![("x", 40.0), ("y", 70.0)].into_iter().map(|(name, value)| AnimSpline { name: name.into(), points: vec![[0.0, value]], ..Default::default() }).collect();
		graph.add(NodeOp::AnimCurve { time: 0.0, splines: points }, "Point").unwrap();
		let shape = graph.add(NodeOp::shape_default(), "Shape").unwrap();
		let context = ContextNode::from_json(1, 0.0, &json!({"pt": [13.0, 21.0]})).unwrap();
		graph.set_binding(shape, "corner_one", "Point").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "corner_one", 1, &context), Some(json!([40.0, 70.0])));
		graph.set_binding(shape, "corner_one", "$pt[0], $pt[1]").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "corner_one", 1, &context), Some(json!([13.0, 21.0])));
		graph.set_binding(shape, "corner_one", "$pt").unwrap();
		assert_eq!(graph.resolved_parameter(shape, "corner_one", 1, &context), Some(json!([13.0, 21.0])));
    }

}
