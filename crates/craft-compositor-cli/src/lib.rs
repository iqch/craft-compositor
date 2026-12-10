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
    css: Option<PathBuf>,
}

fn options_from_args(args: &[String]) -> Result<Options, String> {
    let mut script = None;
    let mut frame = 1;
    let mut overrides = json!({});
    let mut stats = None;
    let mut server = None;
    let mut bind = "127.0.0.1:8765".to_owned();
    let mut endpoint = "/render".to_owned();
    let mut css = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--render" => { if server.replace(false).is_some() { return Err("choose either --render or --server".into()); } }
            "--server" => { if server.replace(true).is_some() { return Err("choose either --render or --server".into()); } }
            "--script" | "--frame" | "--override" | "--stats" | "--bind" | "--endpoint" | "--css" => {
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
                    "--css" => css = Some(PathBuf::from(value)),
                    _ => unreachable!(),
                }
            }
            _ => return Err(format!("unknown argument {}; use --render or --server, --script, --frame, --override, --stats, --bind, --endpoint, --css", args[index])),
        }
        index += 1;
    }
    if server.is_none() { return Err("specify --render or --server".into()); }
    if !endpoint.starts_with('/') || endpoint.contains('?') || endpoint.ends_with('/') || endpoint.len() > 128 { return Err("--endpoint must be a short path beginning with /".into()); }
    Ok(Options { script: script.ok_or("--script is required")?, frame, overrides, stats, server: server.unwrap_or(false), bind, endpoint, css })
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

struct BrowserImage {
    bytes: Vec<u8>,
    mime: &'static str,
    filename: String,
}

fn render_frame(options: &Options, loaded_graph: &Graph, settings: &ProjectSettings, frame: i32, overrides: &Value) -> Result<(Value, Vec<Option<BrowserImage>>), String> {
    // Render requests never touch the source script: overrides and temporary writers are local.
    let mut graph = loaded_graph.clone();
    apply_overrides(&mut graph, overrides)?;
    let mut writers: Vec<(NodeId, String, String)> = graph.nodes().iter().filter_map(|node| match &node.op {
        NodeOp::Write { filename, renderable: true, .. } if !node.disabled => Some((node.id, node.name.clone(), filename.clone())),
        _ => None,
    }).collect();
    if writers.is_empty() && options.server {
        if let Some((source, output)) = graph.nodes().iter().find(|node| matches!(node.op, NodeOp::Viewer) && node.inputs.first().copied().flatten().is_some()).and_then(|node| node.inputs.first().copied().flatten().map(|source| (source, node.input_outputs.first().copied().unwrap_or(0)))) {
            let filename = "viewer-preview.png".to_owned();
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
    let mut previews: Vec<Option<BrowserImage>> = Vec::new();
    for (id, name, filename) in &writers {
        if filename.trim().is_empty() { return Err(format!("Writer {name} has an empty filename; provide --override")); }
        let (prepared, source) = io_pipeline::prepare(&graph, settings, *id, frame)?;
        let context = if options.server { ExecutionContext::MemoryExport } else { ExecutionContext::DiskExport };
        let executor = PacketExecutor::with_context(prepared.clone(), source, context)?.with_node_diagnostics(true);
        let memory = if options.server { Some(io_pipeline::render_to_memory(&executor, &prepared, *id, frame)?) } else { None };
        let bands = if let Some(memory) = &memory { memory.bands } else { io_pipeline::render_to_disk(&executor, &prepared, *id, frame)? };
        for ((observed_frame, node_id), stats) in executor.node_diagnostics() {
            if observed_frame != frame { continue; }
            if let Some((_, executions, hits, ns)) = totals.get_mut(&node_id) {
                *executions += stats.executions;
                *hits += stats.cache_hits;
                *ns = ns.saturating_add(stats.inclusive_ns);
            }
        }
        let index = previews.len();
        if let Some(memory) = memory {
            let display_name = virtual_filename(filename, frame);
            let browser_image = memory.image.map(|frame| BrowserImage { bytes: frame.bytes, mime: frame.mime_type, filename: display_name.clone() });
            let size_bytes = browser_image.as_ref().map(|image| image.bytes.len());
            let preview_url = browser_image.as_ref().filter(|image| browser_previewable(image.mime)).map(|_| format!("{}/image/{index}", options.endpoint));
            let download_url = browser_image.as_ref().map(|_| format!("{}/download/{index}", options.endpoint));
            previews.push(browser_image);
            images.push(json!({"id":id,"node":name,"file":format!("memory://{index}/{display_name}"),"filename":display_name,"storage":"memory","bytes":size_bytes,"bands":bands,"preview_url":preview_url,"download_url":download_url}));
        } else {
            let path = composition_io_files::source_path(filename, frame)?;
            images.push(json!({"id":id,"node":name,"file":path.to_string_lossy(),"storage":"disk","bands":bands,"preview_url":null,"download_url":null}));
            previews.push(None);
        }
    }
    let nodes: Vec<Value> = totals.into_iter().map(|(id, (name, executions, cache_hits, ns))| json!({"id":id,"name":name,"executions":executions,"cache_hits":cache_hits,"inclusive_ns":ns,"inclusive_ms":ns as f64 / 1_000_000.0})).collect();
    let report = json!({"frame":frame,"script":options.script.to_string_lossy(),"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,"writers":images,"nodes":nodes,"engine":composecraft_runtime::SOURCE_REVISION});
    if let Some(path) = &options.stats {
        if let Some(folder) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) { fs::create_dir_all(folder).map_err(|error| error.to_string())?; }
        fs::write(path, serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    }
    Ok((report, previews))
}

fn browser_previewable(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/webp" | "image/bmp")
}

fn virtual_filename(template: &str, frame: i32) -> String {
    let source = Path::new(template).file_name().and_then(|name| name.to_str()).filter(|name| !name.is_empty()).unwrap_or("render.png");
    let expanded = composition_io_files::source_path(source, frame).unwrap_or_else(|_| PathBuf::from(source));
    expanded.file_name().and_then(|name| name.to_str()).unwrap_or("render.png").to_owned()
}

fn safe_attachment_name(name: &str) -> String {
    let sanitized: String = name.chars().map(|character| if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') { character } else { '_' }).take(200).collect();
    if sanitized.is_empty() { "render.bin".to_owned() } else { sanitized }
}

const DEFAULT_CSS: &str = include_str!("web/default.css");
const APP_JS: &str = include_str!("web/app.js");

struct WebState {
    previews: Vec<Option<BrowserImage>>,
    stylesheet: String,
    settings: ProjectSettings,
    graph: Graph,
}

fn reload_script(state: &mut WebState, path: &Path) -> Result<(), String> {
    // Commit the replacement only when the entire script was read and validated.
    let (graph, settings) = load_graph(path)?;
    state.graph = graph;
    state.settings = settings;
    state.previews.clear();
    Ok(())
}

fn project_config(options: &Options, settings: &ProjectSettings) -> Value {
    json!({"first_frame":settings.first_frame,"last_frame":settings.last_frame,"frame_rate":settings.frame_rate,"width":settings.width,"height":settings.height,"script":options.script.to_string_lossy(),"engine":composecraft_runtime::SOURCE_REVISION})
}

fn stylesheet(options: &Options) -> Result<String, String> {
    let mut style = DEFAULT_CSS.to_owned();
    if let Some(path) = &options.css {
        let metadata = fs::metadata(path).map_err(|error| format!("CSS {}: {error}", path.display()))?;
        if metadata.len() > 256 * 1024 { return Err("--css exceeds 256 KiB".into()); }
        let custom = fs::read_to_string(path).map_err(|error| format!("CSS {}: {error}", path.display()))?;
        style.push_str("\n/* user stylesheet */\n");
        style.push_str(&custom);
    }
    Ok(style)
}

fn serve(options: &Options) -> Result<(), String> {
    let (graph, settings) = load_graph(&options.script)?;
    let mut state = WebState { previews: Vec::new(), stylesheet: stylesheet(options)?, settings, graph };
    let listener = TcpListener::bind(&options.bind).map_err(|error| format!("listen {}: {error}", options.bind))?;
    println!("Craft Compositor: http://{}{endpoint}", options.bind, endpoint=options.endpoint);
    for connection in listener.incoming() {
        let mut stream = match connection { Ok(stream) => stream, Err(error) => { eprintln!("connection: {error}"); continue; } };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
        if let Err(error) = handle_request(&mut stream, options, &mut state) {
            let _ = reply(&mut stream, "500 Internal Server Error", "application/json; charset=utf-8", json!({"error":error}).to_string().as_bytes());
        }
    }
    Ok(())
}

fn handle_request(stream: &mut TcpStream, options: &Options, state: &mut WebState) -> Result<(), String> {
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
    if method == "GET" && path == format!("{}/style.css", options.endpoint) {
        return reply(stream, "200 OK", "text/css; charset=utf-8", state.stylesheet.as_bytes());
    }
    if method == "GET" && path == format!("{}/app.js", options.endpoint) {
        return reply(stream, "200 OK", "application/javascript; charset=utf-8", APP_JS.as_bytes());
    }
    if method == "GET" && path == format!("{}/config", options.endpoint) {
        let config = project_config(options, &state.settings);
        return reply(stream, "200 OK", "application/json; charset=utf-8", config.to_string().as_bytes());
    }
    if method == "GET" && path.starts_with(&format!("{}/image/", options.endpoint)) {
        let id = path.rsplit('/').next().ok_or("missing image index")?.parse::<usize>().map_err(|_| "invalid image index")?;
        return match state.previews.get(id).and_then(Option::as_ref) {
            Some(image) => reply(stream, "200 OK", image.mime, &image.bytes),
            None => reply(stream, "404 Not Found", "text/plain; charset=utf-8", b"Image unavailable"),
        };
    }
    if method == "GET" && path.starts_with(&format!("{}/download/", options.endpoint)) {
        let id = path.rsplit('/').next().ok_or("missing download index")?.parse::<usize>().map_err(|_| "invalid download index")?;
        return match state.previews.get(id).and_then(Option::as_ref) {
            Some(image) => reply_attachment(stream, image),
            None => reply(stream, "404 Not Found", "text/plain; charset=utf-8", b"Memory output unavailable"),
        };
    }
    if method == "GET" && path == format!("{}/image", options.endpoint) {
        return match state.previews.iter().flatten().next() {
            Some(image) => reply(stream, "200 OK", image.mime, &image.bytes),
            None => reply(stream, "404 Not Found", "text/plain; charset=utf-8", b"No render image yet"),
        };
    }
    // Never reload on GET, file modification or a render request. Only this explicit POST.
    if path == format!("{}/reload", options.endpoint) {
        if method != "POST" { return reply(stream, "405 Method Not Allowed", "text/plain; charset=utf-8", b"Use POST to reload script"); }
        reload_script(state, &options.script)?;
        let config = project_config(options, &state.settings);
        return reply(stream, "200 OK", "application/json; charset=utf-8", config.to_string().as_bytes());
    }
    if path != options.endpoint { return reply(stream, "404 Not Found", "text/plain; charset=utf-8", b"Unknown endpoint"); }
    match method {
        "GET" => {
            let fields = query_params(query)?;
            let frame = fields.get("frame").map(|value| value.parse::<i32>().map_err(|_| "frame is not i32".to_owned())).transpose()?.unwrap_or(options.frame);
            let overrides = fields.get("override").map(|value| parse_overrides(value)).transpose()?.unwrap_or_else(|| options.overrides.clone());
            let page = form_page(options, &state.settings, frame, &overrides)?;
            reply(stream, "200 OK", "text/html; charset=utf-8", page.as_bytes())
        }
        "POST" => {
            let mut data = vec![0; length];
            reader.read_exact(&mut data).map_err(|error| error.to_string())?;
            let request: Value = serde_json::from_slice(&data).map_err(|error| format!("JSON request: {error}"))?;
            let frame = request.get("frame").and_then(Value::as_i64).map(i32::try_from).transpose().map_err(|_| "frame is outside i32")?.unwrap_or(options.frame);
            let overrides = request.get("override").cloned().unwrap_or_else(|| options.overrides.clone());
            if !overrides.is_object() { return Err("override must be a JSON object".into()); }
            let (report, previews) = render_frame(options, &state.graph, &state.settings, frame, &overrides)?;
            state.previews = previews;
            let primary = report["writers"].as_array().and_then(|writers| writers.iter().find_map(|writer| writer.get("preview_url").and_then(Value::as_str)));
            let response = json!({"image_url":primary,"results":report["writers"],"diagnostics":report});
            reply(stream, "200 OK", "application/json; charset=utf-8", response.to_string().as_bytes())
        }
        _ => reply(stream, "405 Method Not Allowed", "text/plain; charset=utf-8", b"Use GET or POST"),
    }
}

fn reply(stream: &mut TcpStream, status: &str, mime: &str, data: &[u8]) -> Result<(), String> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n", data.len()).map_err(|error| error.to_string())?;
    stream.write_all(data).map_err(|error| error.to_string())
}

fn reply_attachment(stream: &mut TcpStream, image: &BrowserImage) -> Result<(), String> {
    let filename = safe_attachment_name(&image.filename);
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n", image.mime, image.bytes.len(), filename).map_err(|error| error.to_string())?;
    stream.write_all(&image.bytes).map_err(|error| error.to_string())
}

fn form_page(options: &Options, settings: &ProjectSettings, frame: i32, overrides: &Value) -> Result<String, String> {
    let overrides = serde_json::to_string_pretty(overrides).map_err(|error| error.to_string())?;
    let label = options.script.file_name().and_then(|name| name.to_str()).unwrap_or("ComposeCraft project");
    let frame = frame.clamp(settings.first_frame, settings.last_frame);
    Ok(format!(r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Craft Compositor — {title}</title><link rel="stylesheet" href="{endpoint}/style.css"></head>
<body><div id="app" data-endpoint="{endpoint}" data-frame="{frame}">
<header class="topbar"><div class="identity"><span class="brand-icon">C/</span><span class="brand-name">Craft Compositor</span><span class="brand-sub">RENDER CONSOLE</span></div><div class="top-status"><span class="status-dot"></span><span id="status">Ready</span></div></header>
<section class="project-line"><span class="project-name">{title}</span><span class="project-meta">{width} × {height} · {fps} fps</span><button type="button" id="render-now" class="primary-btn">Render frame</button><button type="button" id="reload-script" title="Reload script from disk explicitly">Reload script</button><details class="advanced"><summary>Overrides</summary><div class="advanced-body"><label for="override-json">JSON parameter overrides</label><textarea spellcheck="false" id="override-json">{overrides}</textarea><p>Changes apply to the next render and do not modify the project.</p></div></details></section>
<section class="timeline-panel" aria-label="Timeline"><div class="timeline-head"><div class="timeline-caption">TIMELINE <span id="frame-range"></span></div><div class="frame-controls"><button type="button" id="prev-frame" aria-label="Previous frame">◀</button><label>Frame <input type="number" id="frame-number" value="{frame}" inputmode="numeric"></label><button type="button" id="next-frame" aria-label="Next frame">▶</button></div></div><div class="timeline-track"><input id="frame-slider" aria-label="Select frame" type="range" value="{frame}"><div class="timeline-ticks" id="timeline-ticks"></div></div></section>
<main class="workspace"><section class="preview-panel"><div class="panel-header"><span>RENDER VIEW</span><span id="render-summary">No frame rendered</span></div><div class="preview-area checker" id="preview-area"><img id="preview-image" alt="Rendered frame" hidden><div id="preview-placeholder">Select a frame to render</div></div><div class="preview-footer"><span id="preview-label">—</span><span id="preview-resolution">—</span></div></section><aside class="statistics-panel"><div class="panel-header"><span>STATISTICS</span><span id="stats-frame">—</span></div><div id="stats-summary" class="stats-summary"><span>Render a frame to inspect performance.</span></div><div class="stats-table-wrap"><table class="data-table"><thead><tr><th>Node</th><th class="num">Exec</th><th class="num">Cache</th><th class="num">Time, ms</th></tr></thead><tbody id="stats-rows"></tbody></table></div></aside></main>
<section class="results-panel"><div class="panel-header"><span>RENDER RESULTS</span><span id="result-count">0 outputs</span></div><div class="result-tabs" role="tablist" id="result-tabs" aria-label="Render outputs"></div><div class="result-details" id="result-details">Results from every enabled Writer will appear here.</div></section>
<footer class="footer"><span>Local HTTP renderer · {engine}</span><span id="footer-state">Idle</span></footer>
</div><script src="{endpoint}/app.js"></script></body></html>"#,
        title=html_escape(label), endpoint=html_escape(&options.endpoint), frame=frame, width=settings.width, height=settings.height, fps=settings.frame_rate, overrides=html_escape(&overrides), engine=html_escape(composecraft_runtime::SOURCE_REVISION)))
}

fn html_escape(input: &str) -> String {
    input.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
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
            let (graph, settings) = load_graph(&options.script)?;
            let (report, _) = render_frame(&options, &graph, &settings, options.frame, &options.overrides)?;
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
    #[test]
    fn server_page_has_timeline_result_tabs_and_table_by_default() {
        let args: Vec<String> = ["--server", "--script", "shot.json", "--css", "custom.css"].into_iter().map(str::to_owned).collect();
        let options = options_from_args(&args).unwrap();
        assert_eq!(options.css.as_deref(), Some(Path::new("custom.css")));
        let page = form_page(&options, &ProjectSettings::default(), 13, &json!({"Text": {"label":"<test>"}})).unwrap();
        assert!(page.contains("id=\"frame-slider\""));
        assert!(page.contains("id=\"stats-rows\""));
        assert!(page.contains("id=\"reload-script\""));
        assert!(page.contains("id=\"result-tabs\""));
        assert!(page.contains("&lt;test&gt;"));
        assert!(DEFAULT_CSS.contains(".data-table"));
        assert!(APP_JS.contains("queueRender()"));
    }

    #[test]
    fn server_keeps_validated_graph_until_explicit_reload_and_rejects_bad_replacement() {
        let path = std::env::temp_dir().join(format!("compositor-cli-reload-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let first = json!({"graph":Graph::new(), "settings":{"width":320,"height":240,"first_frame":1,"last_frame":12,"frame_rate":24.0}});
        fs::write(&path, serde_json::to_vec(&first).unwrap()).unwrap();
        let args = vec!["--server".to_owned(), "--script".to_owned(), path.to_string_lossy().into_owned()];
        let options = options_from_args(&args).unwrap();
        let (graph, settings) = load_graph(&options.script).unwrap();
        let mut state = WebState { previews: vec![], stylesheet: String::new(), graph, settings };
        assert_eq!(state.settings.width, 320);
        let second = json!({"graph":Graph::new(), "settings":{"width":800,"height":600,"first_frame":10,"last_frame":90,"frame_rate":25.0}});
        fs::write(&path, serde_json::to_vec(&second).unwrap()).unwrap();
        // A modified script does not change the loaded graph or project settings.
        assert_eq!(state.settings.width, 320);
        assert_eq!(project_config(&options, &state.settings)["last_frame"], 12);
        reload_script(&mut state, &path).unwrap();
        assert_eq!(state.settings.width, 800);
        assert_eq!(state.settings.first_frame, 10);
        fs::write(&path, "not JSON").unwrap();
        assert!(reload_script(&mut state, &path).is_err());
        assert_eq!(state.settings.width, 800);
        fs::remove_file(&path).unwrap();
        assert_eq!(state.settings.last_frame, 90);
        // Rendering from the retained graph does not reopen the missing JSON file.
        let error = render_frame(&options, &state.graph, &state.settings, 10, &json!({})).err().unwrap();
        assert!(error.contains("no renderable Write"));
    }

    #[test]
    fn http_render_uses_virtual_file_and_leaves_writer_path_untouched() {
        let token = format!("compositor-cli-memory-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
        let directory = std::env::temp_dir().join(token);
        let output = directory.join("shot.####.png");
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.0, 0.5, 1.0, 1.0], width: 4, height: 3 }, "Source").unwrap();
        let writer: NodeOp = serde_json::from_value(json!({"kind":"write","filename":output.to_string_lossy(),"first_frame":1,"last_frame":10,"frame_increment":1,"roi_rows":1,"renderable":true,"force_resolution":false})).unwrap();
        let writer_id = graph.add(writer, "Writer").unwrap();
        graph.connect(source, writer_id, 0).unwrap();
        let args = vec!["--server".to_owned(), "--script".to_owned(), "in-memory.json".to_owned()];
        let options = options_from_args(&args).unwrap();
        let (report, previews) = render_frame(&options, &graph, &ProjectSettings::default(), 2, &json!({})).unwrap();
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].as_ref().unwrap().mime, "image/png");
        assert_eq!(&previews[0].as_ref().unwrap().bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(report["writers"][0]["storage"], "memory");
        assert_eq!(report["writers"][0]["filename"], "shot.0002.png");
        assert_eq!(report["writers"][0]["preview_url"], "/render/image/0");
        assert_eq!(report["writers"][0]["download_url"], "/render/download/0");
        assert!(!directory.exists());
        let (again, _) = render_frame(&options, &graph, &ProjectSettings::default(), 3, &json!({})).unwrap();
        assert_eq!(again["writers"][0]["filename"], "shot.0003.png");
        assert!(!directory.exists());
        let disk = Options { server: false, ..options };
        let (written, _) = render_frame(&disk, &graph, &ProjectSettings::default(), 2, &json!({})).unwrap();
        assert_eq!(written["writers"][0]["storage"], "disk");
        assert!(directory.join("shot.0002.png").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn http_viewer_fallback_is_virtual_and_download_name_is_safe() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 3, height: 2 }, "Source").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(source, viewer, 0).unwrap();
        let options = options_from_args(&["--server".into(), "--script".into(), "graph.json".into()]).unwrap();
        let (report, images) = render_frame(&options, &graph, &ProjectSettings::default(), 1, &json!({})).unwrap();
        assert_eq!(report["writers"][0]["storage"], "memory");
        assert_eq!(report["writers"][0]["filename"], "viewer-preview.png");
        assert!(!images[0].as_ref().unwrap().bytes.is_empty());
        assert_eq!(safe_attachment_name("a\r\nInjected: yes.png"), "a__Injected__yes.png");
        assert!(!browser_previewable("image/x-exr"));
    }

    #[test]
    fn per_render_override_changes_only_cloned_graph() {
        let mut source = Graph::new();
        let writer: NodeOp = serde_json::from_value(json!({"kind":"write","filename":"shot.png","first_frame":1,"last_frame":1,"frame_increment":1,"renderable":false,"force_resolution":false})).unwrap();
        source.add(writer, "Writer").unwrap();
        let original = serde_json::to_value(&source).unwrap();
        let mut request = source.clone();
        apply_overrides(&mut request, &json!({"Writer":{"renderable":true}})).unwrap();
        assert_eq!(serde_json::to_value(&source).unwrap(), original);
        assert_ne!(serde_json::to_value(&request).unwrap(), original);
    }

}
