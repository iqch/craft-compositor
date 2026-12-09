#![forbid(unsafe_code)]

use composition_core::{Graph, NodeId, NodeOp};
use composition_engine::{ExecutionContext, PacketExecutor};
use composecraft_runtime::{io_pipeline, ProjectSettings};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Options {
    script: PathBuf,
    frame: i32,
    overrides: Value,
    stats: Option<PathBuf>,
    server: bool,
    bind: String,
    endpoint: String,
}

fn options_from_args(args: &[String]) -> Result<Options, String> {
    let mut script = None;
    let mut frame = 1;
    let mut overrides = json!({});
    let mut stats = None;
    let mut server = None;
    let mut bind = "127.0.0.1:8765".to_owned();
    let mut endpoint = "/render".to_owned();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--render" => { if server.replace(false).is_some() { return Err("choose either --render or --server".into()); } }
            "--server" => { if server.replace(true).is_some() { return Err("choose either --render or --server".into()); } }
            "--script" | "--frame" | "--override" | "--stats" | "--bind" | "--endpoint" => {
                let option = args[index].as_str();
                index += 1;
                let value = args.get(index).ok_or_else(|| format!("{option} needs a value"))?;
                match option {
                    "--script" => script = Some(PathBuf::from(value)),
                    "--frame" => frame = value.parse().map_err(|_| "--frame requires an i32".to_owned())?,
                    "--override" => overrides = parse_overrides(value)?,
                    "--stats" => stats = Some(PathBuf::from(value)),
                    "--bind" => bind = value.clone(),
                    "--endpoint" => endpoint = value.clone(),
                    _ => unreachable!(),
                }
            }
            _ => return Err(format!("unknown argument {}; use --render or --server, --script, --frame, --override, --stats, --bind, --endpoint", args[index])),
        }
        index += 1;
    }
    if server.is_none() { return Err("specify --render or --server".into()); }
    if !endpoint.starts_with('/') || endpoint.contains('?') || endpoint.ends_with('/') || endpoint.len() > 128 { return Err("--endpoint must be a short path beginning with /".into()); }
    Ok(Options { script: script.ok_or("--script is required")?, frame, overrides, stats, server: server.unwrap_or(false), bind, endpoint })
}

fn parse_overrides(text: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("override JSON: {error}"))?;
    let values = value.as_object().ok_or("--override must be an object keyed by node names")?;
    if values.values().any(|entry| !entry.is_object()) { return Err("each overridden node must contain an object of parameters".into()); }
    Ok(value)
}

fn apply_overrides(graph: &mut Graph, overrides: &Value) -> Result<(), String> {
    let entries = overrides.as_object().ok_or("override must be an object")?;
    for (name, params) in entries {
        let mut matches = graph.nodes().iter().filter(|node| node.name == *name);
        let node = matches.next().cloned().ok_or_else(|| format!("override node {name:?} not found"))?;
        if matches.next().is_some() { return Err(format!("override node name {name:?} is ambiguous")); }
        let mut value = serde_json::to_value(&node.op).map_err(|error| error.to_string())?;
        let fields = value.as_object_mut().ok_or("node operation is not an object")?;
        for (key, new_value) in params.as_object().ok_or("override fields must be an object")? {
            let existing = fields.get(key).ok_or_else(|| format!("node {name:?} has no parameter {key:?}"))?;
            if !same_type(existing, new_value) { return Err(format!("type mismatch for {name}.{key}")); }
            fields.insert(key.clone(), new_value.clone());
        }
        let op: NodeOp = serde_json::from_value(value).map_err(|error| format!("invalid override for {name}: {error}"))?;
        graph.set_op(node.id, op).map_err(|error| format!("override for {name}: {error}"))?;
    }
    Ok(())
}

fn same_type(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Null, _) => true,
        (Value::Bool(_), Value::Bool(_)) => true,
        (Value::Number(_), Value::Number(_)) => true,
        (Value::String(_), Value::String(_)) => true,
        (Value::Array(_), Value::Array(_)) => true,
        (Value::Object(_), Value::Object(_)) => true,
        _ => false,
    }
}

fn load_graph(path: &Path) -> Result<(Graph, ProjectSettings), String> {
    let data = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if data.len() > 32 * 1024 * 1024 { return Err("script exceeds 32 MiB".into()); }
    let value: Value = serde_json::from_slice(&data).map_err(|error| error.to_string())?;
    let graph: Graph = serde_json::from_value(value.get("graph").cloned().ok_or("script has no graph")?).map_err(|error| format!("script graph: {error}"))?;
    let settings: ProjectSettings = serde_json::from_value(value.get("settings").cloned().unwrap_or_else(|| serde_json::to_value(ProjectSettings::default()).unwrap_or_default())).map_err(|error| format!("script settings: {error}"))?;
    graph.validate().map_err(|error| error.to_string())?;
    settings.validate()?;
    Ok((graph, settings))
}

fn render_frame(options: &Options, frame: i32, overrides: &Value) -> Result<(Value, Option<(Vec<u8>, String)>), String> {
    let (mut graph, settings) = load_graph(&options.script)?;
    apply_overrides(&mut graph, overrides)?;
    let mut writers: Vec<(NodeId, String, String)> = graph.nodes().iter().filter_map(|node| match &node.op {
        NodeOp::Write { filename, renderable: true, .. } if !node.disabled => Some((node.id, node.name.clone(), filename.clone())),
        _ => None,
    }).collect();
    if writers.is_empty() && options.server {
        if let Some((source, output)) = graph.nodes().iter().find(|node| matches!(node.op, NodeOp::Viewer) && node.inputs.first().copied().flatten().is_some()).and_then(|node| node.inputs.first().copied().flatten().map(|source| (source, node.input_outputs.first().copied().unwrap_or(0)))) {
            let filename = env::temp_dir().join(format!("craft-compositor_cli-{}-{frame}.png", std::process::id())).to_string_lossy().into_owned();
            let temporary: NodeOp = serde_json::from_value(json!({"kind":"write","filename":filename,"first_frame":frame,"last_frame":frame,"frame_increment":1,"renderable":true,"force_resolution":false})).map_err(|error| error.to_string())?;
            let id = graph.add(temporary, "Preview Viewer").map_err(|error| error.to_string())?;
            graph.connect_output(source, output, id, 0).map_err(|error| error.to_string())?;
            writers.push((id, "Preview Viewer".into(), filename));
        }
    }
    if writers.is_empty() { return Err("no renderable Write in graph (or connected Viewer for HTTP preview)".into()); }
    let mut images = Vec::new();
    let mut totals: BTreeMap<NodeId, (String, u64, u64, u128)> = graph.nodes().iter().map(|node| (node.id, (node.name.clone(), 0, 0, 0))).collect();
    let started = Instant::now();
    let mut preview = None;
    for (id, name, filename) in &writers {
        if filename.trim().is_empty() { return Err(format!("Writer {name} has an empty filename; provide --override")); }
        let (prepared, source) = io_pipeline::prepare(&graph, &settings, *id, frame)?;
        let executor = PacketExecutor::with_context(prepared.clone(), source, ExecutionContext::DiskExport)?.with_node_diagnostics(true);
        let bands = io_pipeline::render_to_disk(&executor, &prepared, *id, frame)?;
        for ((observed_frame, node_id), stats) in executor.node_diagnostics() {
            if observed_frame != frame { continue; }
            if let Some((_, executions, hits, ns)) = totals.get_mut(&node_id) {
                *executions += stats.executions;
                *hits += stats.cache_hits;
                *ns = ns.saturating_add(stats.inclusive_ns);
            }
        }
        let path = composition_io_files::source_path(filename, frame)?;
        if preview.is_none() {
            if let Ok(bytes) = fs::read(&path) {
                if let Some(mime) = image_mime(&path) { preview = Some((bytes, mime.to_owned())); }
            }
        }
        images.push(json!({"id": id, "node": name, "file": path.to_string_lossy(), "bands": bands}));
    }
    let nodes: Vec<Value> = totals.into_iter().map(|(id, (name, executions, cache_hits, ns))| json!({"id":id,"name":name,"executions":executions,"cache_hits":cache_hits,"inclusive_ns":ns,"inclusive_ms":ns as f64 / 1_000_000.0})).collect();
    let report = json!({"frame":frame,"script":options.script.to_string_lossy(),"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,"writers":images,"nodes":nodes,"engine":composecraft_runtime::SOURCE_REVISION});
    if let Some(path) = &options.stats {
        if let Some(folder) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) { fs::create_dir_all(folder).map_err(|error| error.to_string())?; }
        fs::write(path, serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    }
    Ok((report, preview))
}

fn image_mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "webp" => Some("image/webp"), "bmp" => Some("image/bmp"), _ => None,
    }
}

fn serve(options: &Options) -> Result<(), String> {
    let listener = TcpListener::bind(&options.bind).map_err(|error| format!("listen {}: {error}", options.bind))?;
    println!("Craft Compositor: http://{}{endpoint}", options.bind, endpoint=options.endpoint);
    let mut image = None;
    for connection in listener.incoming() {
        let mut stream = match connection { Ok(stream) => stream, Err(error) => { eprintln!("connection: {error}"); continue; } };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
        if let Err(error) = handle_request(&mut stream, options, &mut image) { let _ = reply(&mut stream, "500 Internal Server Error", "application/json", json!({"error":error}).to_string().as_bytes()); }
    }
    Ok(())
}

fn handle_request(stream: &mut TcpStream, options: &Options, image: &mut Option<(Vec<u8>, String)>) -> Result<(), String> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
    let mut first = String::new();
    reader.read_line(&mut first).map_err(|error| error.to_string())?;
    let mut parts = first.split_whitespace();
    let method = parts.next().ok_or("empty HTTP request")?;
    let target = parts.next().ok_or("missing HTTP target")?;
    if target.len() > 16_384 { return Err("request URL too long".into()); }
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|error| error.to_string())?;
        if line == "\r\n" || line == "\n" || line.is_empty() { break; }
        if let Some((header, value)) = line.split_once(':') {
            if header.eq_ignore_ascii_case("content-length") { length = value.trim().parse::<usize>().map_err(|_| "bad content-length")?; }
        }
    }
    if length > 1024 * 1024 { return Err("request body exceeds 1 MiB".into()); }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method == "GET" && path == format!("{}/image", options.endpoint) {
        return match image { Some((bytes, mime)) => reply(stream, "200 OK", mime, bytes), None => reply(stream, "404 Not Found", "text/plain", b"No render image yet") };
    }
    if path != options.endpoint { return reply(stream, "404 Not Found", "text/plain", b"Unknown endpoint"); }
    let (frame, overrides, html) = match method {
        "GET" => {
            if query.is_empty() { return reply(stream, "200 OK", "text/html; charset=utf-8", form_page(options).as_bytes()); }
            let fields = query_params(query)?;
            let frame = fields.get("frame").map(|value| value.parse::<i32>().map_err(|_| "frame is not i32".to_owned())).transpose()?.unwrap_or(options.frame);
            let overrides = fields.get("override").map(|value| parse_overrides(value)).transpose()?.unwrap_or_else(|| options.overrides.clone());
            (frame, overrides, true)
        }
        "POST" => {
            let mut data = vec![0; length];
            reader.read_exact(&mut data).map_err(|error| error.to_string())?;
            let request: Value = serde_json::from_slice(&data).map_err(|error| format!("JSON request: {error}"))?;
            let frame = request.get("frame").and_then(Value::as_i64).map(i32::try_from).transpose().map_err(|_| "frame is outside i32")?.unwrap_or(options.frame);
            let overrides = request.get("override").cloned().unwrap_or_else(|| options.overrides.clone());
            if !overrides.is_object() { return Err("override must be a JSON object".into()); }
            (frame, overrides, false)
        }
        _ => return reply(stream, "405 Method Not Allowed", "text/plain", b"Use GET or POST"),
    };
    let (report, rendered_image) = render_frame(options, frame, &overrides)?;
    *image = rendered_image;
    if html {
        let stats = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        let img = if image.is_some() { format!("<img src=\"{}/image\" alt=\"Rendered frame\" style=\"max-width:55vw;max-height:75vh\">", options.endpoint) } else { String::from("<p>No browser-displayable Writer output (PNG/JPEG/WebP/BMP).</p>") };
        let body = format!("<!doctype html><html><meta charset=\"utf-8\"><title>Craft Compositor</title><body><h2>Frame {frame}</h2><div style=\"display:flex;gap:20px\">{img}<pre style=\"white-space:pre-wrap\">{}</pre></div></body></html>", html_escape(&stats));
        reply(stream, "200 OK", "text/html; charset=utf-8", body.as_bytes())
    } else {
        let result = json!({"image_url": if image.is_some() { Some(format!("{}/image", options.endpoint)) } else { None }, "diagnostics":report});
        reply(stream, "200 OK", "application/json", result.to_string().as_bytes())
    }
}

fn reply(stream: &mut TcpStream, status: &str, mime: &str, data: &[u8]) -> Result<(), String> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", data.len()).map_err(|error| error.to_string())?;
    stream.write_all(data).map_err(|error| error.to_string())
}

fn form_page(options: &Options) -> String {
    format!("<!doctype html><html><meta charset=\"utf-8\"><title>Craft Compositor</title><body><h2>Craft Compositor</h2><form method=\"GET\" action=\"{}\"><label>Frame <input name=\"frame\" type=\"number\" value=\"{}\"></label><label>Override JSON <input name=\"override\" size=\"70\" value=\"{{}}\"></label><button type=\"submit\">Render</button></form></body></html>", options.endpoint, options.frame)
}

fn html_escape(input: &str) -> String {
    input.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn query_params(query: &str) -> Result<BTreeMap<String, String>, String> {
    let mut result = BTreeMap::new();
    for item in query.split('&').filter(|value| !value.is_empty()) {
        let (name, value) = item.split_once('=').unwrap_or((item, ""));
        result.insert(decode_percent(name)?, decode_percent(value)?);
    }
    Ok(result)
}

fn decode_percent(input: &str) -> Result<String, String> {
    let mut result = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3).ok_or("incomplete percent encoding")?;
            let text = std::str::from_utf8(hex).map_err(|error| error.to_string())?;
            result.push(u8::from_str_radix(text, 16).map_err(|_| "bad percent encoding")?);
            i += 3;
        } else {
            result.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8(result).map_err(|error| error.to_string())
}

pub fn main_entry() {
    let result = (|| {
        let options = options_from_args(&env::args().skip(1).collect::<Vec<_>>())?;
        if options.server { serve(&options) } else {
            let (report, _) = render_frame(&options, options.frame, &options.overrides)?;
            println!("{}", serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?);
            Ok(())
        }
    })();
    if let Err(error) = result { eprintln!("Craft Compositor: {error}"); std::process::exit(1); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_render_mode_and_typed_node_overrides() {
        let args: Vec<String> = ["--render", "--script", "shot.json", "--frame", "12", "--override", r#"{"Write":{"renderable":true,"filename":"shot.png"}}"#].into_iter().map(str::to_owned).collect();
        let options = options_from_args(&args).unwrap();
        assert!(!options.server);
        assert_eq!(options.frame, 12);
        assert_eq!(options.overrides["Write"]["renderable"], json!(true));
        assert_eq!(options.overrides["Write"]["filename"], json!("shot.png"));
    }

    #[test]
    fn cli_server_mode_accepts_custom_endpoint_and_rejects_invalid_override() {
        let args: Vec<String> = ["--server", "--script", "shot.json", "--endpoint", "/production/render"].into_iter().map(str::to_owned).collect();
        let options = options_from_args(&args).unwrap();
        assert!(options.server);
        assert_eq!(options.endpoint, "/production/render");
        assert!(parse_overrides(r#"{"Write":false}"#).is_err());
    }
}
