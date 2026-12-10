# Craft Compositor CLI — independent render/HTTP client (R70 behavior; R71 docs)

`craft-compositor_cli.exe` is a **standalone client** of the Craft Compositor libraries, not an API inside `composecraft-runtime`, `composition-engine` or the ComposeCraft GUI. Source package: `crates/craft-compositor-cli` (`craft-compositor-cli` Cargo package, `craft-compositor_cli` binary). Its CLI/HTTP implementation resides entirely in that client. The runtime remains a reusable execution and I/O API without HTTP listeners, browser pages or CLI argument parsing.

## Server port and URL

**Set the server port with `--bind HOST:PORT`.** The default is `127.0.0.1:8765`. Example: port **9000** on the local computer:

```powershell
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:9000 --endpoint /render
# In the browser: http://127.0.0.1:9000/render
```

The `--endpoint` value is a **URL path** (`/render`, `/production/render`, etc.), *not* a port. With `--endpoint /studio`, the example URL becomes `http://127.0.0.1:9000/studio`. The CLI does **not** currently accept a separate `--port 9000` flag, an environment variable for the port, or a bare `--bind 9000` value. Use an address with a colon and port. To change the port of an already running server, stop the CLI process and restart it with the new `--bind`; there is no hot-rebind command.

For a different TCP port, change both the command and browser URL. `127.0.0.1` restricts access to the same computer. Binding `0.0.0.0:9000` could expose the unauthenticated service to other machines, **not recommended**; the CLI has no TLS or access control. The process prints the listening URL on startup. If startup fails with an address/port-in-use error, choose another port or stop the existing listener (closing a browser tab does not stop the executable). If the executable cannot be replaced during `cargo build --release`, terminate the running CLI process first.

From CMD instead of PowerShell, the same executable and flags work:

```cmd
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:9000
```

## Build and distribution

From the **Craft Compositor repository**:

```powershell
cargo test --workspace --jobs 8
cargo build --release --workspace --jobs 8
```

The ordinary workspace build produces `target\release\craft-compositor_cli.exe`. For a focused build, without building the GUI or unrelated client binaries:

```powershell
cargo build --release -p craft-compositor-cli --bin craft-compositor_cli --jobs 8
```

The **ComposeCraft** workspace (CC-R137) has a separate distribution package which builds this same client beside `composecraft.exe` during its normal workspace build. That package uses the published Git revision of Craft Compositor: publish and validate the core first, then update the consuming lockfile. ComposeCraft does not invoke the CLI. AniCraft does not build the CLI merely by depending on the libraries. A dependency on `composecraft-runtime` does not itself build Cargo binaries of dependencies.

## Input and modes

The input `--script` is a saved ComposeCraft JSON project with `graph` and optional `settings`. In one-shot `--render` mode, the CLI loads and validates the script once. In `--server` mode, it loads the script exactly once at startup and retains the validated graph/settings in memory for every render until an explicit reload. Required: exactly one of `--render` or `--server`, plus `--script PATH`. The frame defaults to `1`. Optional arguments are `--frame N`, `--override JSON`, `--stats PATH`, `--bind HOST:PORT`, `--endpoint /PATH` and `--css PATH` (the latter affects the HTTP browser interface only).

Render once (PowerShell syntax; use the quoting rules of your own shell):

```powershell
.\target\release\craft-compositor_cli.exe --render --script .\shot.json --frame 24 --stats .\logs\frame24.json --override '{"Write":{"renderable":true,"filename":"D:/renders/frame.####.png"}}'
```

`--render` runs all **enabled Write nodes with `renderable=true`**, reporting an error when none qualify. It does not render a Viewer as a substitute. Write output paths follow the file pipeline's usual frame-sequence substitution, and image files are written by the regular Writer pipeline. The CLI prints a JSON report to stdout; `--stats` additionally writes the pretty-printed JSON to that path, creating parent folders as needed. A failed render returns an error/nonzero exit status.

The `Write.renderable` property defaults to `false`, including older project files without that property. Ordinary Viewer preview and explicitly controlled Writer behavior in other clients are **not** disabled by this flag; it controls the CLI's automatic Writer selection. Set it in the document editor or override it per invocation.

## JSON parameter overrides

`--override` is a JSON **object** whose keys are **exact node names** and whose values are objects of serialized `NodeOp` parameter names and replacement values:

```json
{
  "Write": {
    "renderable": true,
    "filename": "D:/render_tests/shot.####.png"
  },
  "Background": {
    "width": 1920,
    "height": 1080
  }
}
```

The node must exist and its name must be unambiguous. Parameter names must exist in that node's serialized operation. Types must match at the JSON category level (string, number, boolean, array, object; `null` accepts a new value), and the new `NodeOp` must deserialize and pass graph validation. Nested fields are replaced as entire JSON values rather than deep-merged. Overrides are applied **to an in-memory graph only**: the source script is not rewritten. No special Writer filename flag exists; filename changes use this same mechanism.

## HTTP API and server lifetime

The endpoint path in the examples below is `/render`; replace it consistently when using another `--endpoint` value. A **GET** opens/serves the browser interface; the JavaScript then triggers an initial POST render. The GET handler itself does **not** render a frame.

```powershell
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:8765 --endpoint /render --frame 1
```

`--bind` defaults to `127.0.0.1:8765`, and `--endpoint` to `/render`. The endpoint must begin with `/`, have no query string or trailing slash and be at most 128 characters. The process keeps listening until it is terminated.

| Request | Result |
| --- | --- |
| `GET /render` | Embedded browser render console. The HTTP GET does not render, but the console JavaScript automatically submits its initial render. |
| `GET /render?frame=24` | Returns the render console, initially positioned at frame 24. Rendering is launched by its JavaScript; no output is created by the GET itself. |
| `POST /render` with JSON body | Renders frame and returns JSON containing `image_url` and `diagnostics`. |
| `GET /render/image` | Returns the first virtual rendered image from the latest successful request, if available. |
| `GET /render/image/N` | Returns the N-th completed Writer output directly from the server memory buffer, with its encoded image media type. |
| `GET /render/download/N` | Downloads the N-th in-memory Writer output with an attachment filename. Works for all supported Writer image formats. |
| `POST /render/reload` | Explicitly load and validate the script from disk, atomically replace the in-memory graph/settings, and return updated project configuration. No file watching occurs. |

Example POST request body:

```json
{
  "frame": 24,
  "override": {
    "Write": {"renderable": true, "filename": "D:/render_tests/frame24.png"}
  }
}
```

PowerShell API examples (the CLI must already be running on port 9000):

```powershell
$base = 'http://127.0.0.1:9000/render'
Invoke-RestMethod -Uri "$base/config"
Invoke-RestMethod -Method Post -Uri $base -ContentType 'application/json' -Body '{"frame":24,"override":{}}'
Invoke-WebRequest -Uri "$base/download/0" -OutFile '.\frame24.png'
# Only this explicit command rereads the saved script JSON:
Invoke-RestMethod -Method Post -Uri "$base/reload"
```

The download example assumes Writer result index 0 is a PNG; use `results[0].filename` / `results[0].download_url` to choose the actual format and name. An image URL is valid only until a later successful render, successful Reload, or process exit. `GET /render/config` reports the currently **loaded** script settings. `POST /render/reload` is not an HTTP GET and is not triggered by modifying the JSON file's modification time.

The server runs the same enabled/renderable Writers as CLI mode, but **all HTTP Writer output is encoded in memory**. The source JSON graph remains in memory until explicit Reload; however each render creates its own executor and does not promise a persistent packet cache between HTTP calls. It never writes render files to the Writer's filename path. The result list contains `storage: "memory"`, a virtual `memory://...` file identifier, `filename`, encoded byte count, `download_url`, and `preview_url` for browser-displayable formats. **Only in HTTP server mode**, if no Writer qualifies, it creates an in-memory temporary Writer for the first **connected Viewer**; the graph on disk is not modified and no temporary PNG file is created. PNG, JPEG, WebP and BMP can be previewed in the browser; TIFF, TGA and EXR can be downloaded directly from memory without any temporary file. The server returns diagnostics even for formats the browser cannot display. The CLI's one-shot `--render` remains a disk export and reports `storage: "disk"`. `--stats PATH` remains an explicit, independent request to write a statistics JSON file in either mode.

The script is **not** reloaded for each frame, a fresh browser request, or when its modification time changes. Every render uses the loaded graph, cloning it in memory to apply overrides and temporary preview Writers. Use `POST /render/reload` or the **Reload script** button to explicitly reread the original `--script` path and replace the active graph/settings only after full parse and validation; if reload fails, the old graph remains available. Reload clears the last preview images. The current HTTP implementation processes incoming connections **sequentially** and holds the virtual files for the most recent successful frame request in memory; a subsequent successful render replaces them. The memory buffer is discarded on explicit script reload or process exit. It is a local production/debugging helper, **not a hardened multi-user render farm**: it has no authentication, access control, path sandbox or TLS. Keep `--bind` on loopback, particularly because requests can override Writer paths. HTTP request-body limit is 1 MiB and script-file limit is 32 MiB. Run it only with trusted projects and clients.

## Statistics and limitations

CLI JSON reports contain `frame`, `script`, `engine` (runtime revision), total `elapsed_ms`, `writers` (node, file, bands) and `nodes` (node ID/name, `executions`, `cache_hits`, `inclusive_ns`, `inclusive_ms`). See [node diagnostics](node-diagnostics.md) for interpretation, and [channel packets](packet-channels.md) for provenance and dirty-channel semantics.

The CLI is a separate process, not a plugin or control channel inside AniCraft/ComposeCraft. Its current implementation is not a job scheduler, does not concurrently serve multiple HTTP clients, and does not automatically output arbitrary graph nodes without an enabled Writer or a connected Viewer in server mode.

## Browser interface (CORE-R66)

In server mode, `GET /render` opens a **single-page render console** instead of the old form page. No web framework or external CDN is required. The built-in dark theme, timeline control and JavaScript are embedded in the CLI executable.

```powershell
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:8765 --endpoint /render --frame 1 --css .\custom.css
```

`--css PATH` is optional. The default CSS always loads first; a custom UTF-8 stylesheet (maximum 256 KiB) is appended after it, so it can override colors, spacing, table formatting and layout. Missing/invalid CSS fails server startup with a useful error. Changes to the custom CSS file take effect after restarting the CLI server. Passing `--css` in one-shot `--render` mode has no effect on files generated by the render engine.

The console reads `first_frame`, `last_frame`, `frame_rate`, width and height from the script loaded at server startup, not by rereading the file on every request. The **Reload script** button explicitly refreshes these values and renders the selected frame again after a successful reload. Dragging/clicking the timeline or entering a frame number triggers an HTTP POST render automatically, with no browser navigation. When a render is still processing, selecting more frames queues only the last requested frame instead of starting many simultaneous renders. The initial frame also renders automatically. The **Render frame** button can rerun the same frame, including edited JSON overrides.

After each completed render, the main preview displays the selected output. **All enabled Writer outputs** appear as tabs below the preview, including their file paths and the number of rendered bands. Clicking a result tab changes the preview without rerendering. A side panel shows elapsed time, node execution totals, cache hits, and an automatically sorted per-node timing table. The table uses a compact, dark, alternating-row style with a sticky header by default. Unsupported browser image formats remain downloadable; the latest completed virtual file set is retained in server memory (including TIFF/TGA/EXR), without a documented 64 MiB per-image cap; monitor memory use for large frames or many Writers.

HTTP routes:

| Route | Purpose |
| --- | --- |
| `GET /render` and `GET /render?frame=N&override=...` | Load the render console and select its initial frame and overrides. |
| `GET /render/config` | JSON project time range, frame rate, resolution and source revision from the **loaded** script. |
| `POST /render/reload` | Reload script explicitly from the original path, returning the updated configuration. On failure the existing graph stays loaded. |
| `GET /render/style.css` | Built-in CSS with optional custom overrides appended. |
| `GET /render/app.js` | Built-in browser controller. |
| `POST /render` | Render JSON request `{ "frame": N, "override": {} }` and return `diagnostics`, `results`, and legacy `image_url`. |
| `GET /render/image/N` | Encoded virtual image for output tab `N` from the latest render. Browser display depends on MIME type. |
| `GET /render/image` | Backward-compatible first available in-memory output; browser display requires a supported image type. |
| `GET /render/download/N` | Download N-th encoded in-memory image as an attachment (including TIFF, TGA and EXR). |

The HTTP server still processes one connection at a time; selecting frames does **not** make the rendering engine a concurrent multi-user HTTP service. The interface and HTTP API are contained entirely in the standalone `craft-compositor-cli` package. No ComposeCraft GUI or engine changes are necessary.

## Script lifetime (CORE-R69)

`--server` owns one in-memory `Graph` and `ProjectSettings`, created after reading `--script` once at startup. A render uses a clone of this graph, allowing per-request `override` values and fallback Viewer preview Writer to remain temporary. Closing or reopening the web page, selecting frames, and changing the underlying JSON on disk **do not** trigger script loading or filesystem modification checks. `POST <endpoint>/reload` is the only operation that rereads the JSON during that server session; its response contains the latest project settings. A failed reload retains the previous graph, settings and preview images. Successful reload clears previews and updates the timeline. The browser button starts a new render once explicit reload succeeds. These rules concern the **script JSON**; source images, media or Writer output files can still be accessed by the rendering pipeline as needed. `PacketExecutor` and frame rendering caches are independent of this script lifetime: CORE-R69 does not promise cross-request render cache reuse.

## In-memory Writer output (CORE-R70)

The HTTP server switches execution to the shared `MemoryExport` context and uses the internal `composecraft_runtime::io_pipeline::render_to_memory` API. The same Write ROI bands, resize, crop, interpolation, format and frame-range rules apply. `GET /render/download/N` returns the encoded image bytes with a sanitized attachment filename. No file watcher, disk render output or temporary file is involved. Scripts are still reloaded **only** via `POST /render/reload`. For third-party Rust hosts, see [memory-write.md](memory-write.md).
