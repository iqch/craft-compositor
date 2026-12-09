# Craft Compositor CLI — independent render/HTTP client (R64)

`craft-compositor_cli.exe` is a **standalone client** of the Craft Compositor libraries, not an API inside `composecraft-runtime`, `composition-engine` or the ComposeCraft GUI. Source package: `crates/craft-compositor-cli` (`craft-compositor-cli` Cargo package, `craft-compositor_cli` binary). Its CLI/HTTP implementation resides entirely in that client. The runtime remains a reusable execution and I/O API without HTTP listeners, browser pages or CLI argument parsing.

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

The input `--script` is a saved ComposeCraft JSON project with `graph` and optional `settings`. In one-shot `--render` mode, the CLI loads and validates the script once. In `--server` mode, it loads the script exactly once at startup and retains the validated graph/settings in memory for every render until an explicit reload. Required: exactly one of `--render` or `--server`, plus `--script PATH`. The frame defaults to `1`. Optional arguments are `--frame N`, `--override JSON`, `--stats PATH`, `--bind HOST:PORT`, and `--endpoint /PATH`.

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

## HTTP server

```powershell
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:8765 --endpoint /render --frame 1
```

`--bind` defaults to `127.0.0.1:8765`, and `--endpoint` to `/render`. The endpoint must begin with `/`, have no query string or trailing slash and be at most 128 characters. The process keeps listening until it is terminated.

| Request | Result |
| --- | --- |
| `GET /render` | Simple browser form (frame and override JSON). Does not render until submitted. |
| `GET /render?frame=24` | Renders frame 24; returns an HTML page with diagnostics and image when displayable. `override=` may carry URL-encoded JSON. |
| `POST /render` with JSON body | Renders frame and returns JSON containing `image_url` and `diagnostics`. |
| `GET /render/image` | Returns the last browser-displayable rendered image (if available). |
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

The server runs the same enabled/renderable Writers as CLI mode. **Only in HTTP server mode**, if no Writer qualifies, it can create a temporary writer for the first **connected Viewer** and use that to supply the image. This is a temporary in-memory graph change, not an edit to the saved project. Previewable formats currently recognized for browser display are PNG, JPEG, WebP and BMP; other Writer formats may still render to disk without a browser preview. The server returns JSON diagnostics even when the image is not browser-displayable.

The script is **not** reloaded for each frame, a fresh browser request, or when its modification time changes. Every render uses the loaded graph, cloning it in memory to apply overrides and temporary preview Writers. Use `POST /render/reload` or the **Reload script** button to explicitly reread the original `--script` path and replace the active graph/settings only after full parse and validation; if reload fails, the old graph remains available. Reload clears the last preview images. The current HTTP implementation processes incoming connections **sequentially** and holds only the most recent preview image in memory. It is a local production/debugging helper, **not a hardened multi-user render farm**: it has no authentication, access control, path sandbox or TLS. Keep `--bind` on loopback, particularly because requests can override Writer paths. HTTP request-body limit is 1 MiB and script-file limit is 32 MiB. Run it only with trusted projects and clients.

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

After each completed render, the main preview displays the selected output. **All enabled Writer outputs** appear as tabs below the preview, including their file paths and the number of rendered bands. Clicking a result tab changes the preview without rerendering. A side panel shows elapsed time, node execution totals, cache hits, and an automatically sorted per-node timing table. The table uses a compact, dark, alternating-row style with a sticky header by default. Unsupported browser image formats still show their output paths; only PNG/JPEG/WebP/BMP previews are retained in server memory (up to 64 MiB per image).

HTTP routes:

| Route | Purpose |
| --- | --- |
| `GET /render` and `GET /render?frame=N&override=...` | Load the render console and select its initial frame and overrides. |
| `GET /render/config` | JSON project time range, frame rate, resolution and source revision from the **loaded** script. |
| `POST /render/reload` | Reload script explicitly from the original path, returning the updated configuration. On failure the existing graph stays loaded. |
| `GET /render/style.css` | Built-in CSS with optional custom overrides appended. |
| `GET /render/app.js` | Built-in browser controller. |
| `POST /render` | Render JSON request `{ "frame": N, "override": {} }` and return `diagnostics`, `results`, and legacy `image_url`. |
| `GET /render/image/N` | Browser image for output tab `N` from the latest render (if previewable). |
| `GET /render/image` | Backward-compatible first browser-previewable image from the latest render. |

The HTTP server still processes one connection at a time; selecting frames does **not** make the rendering engine a concurrent multi-user HTTP service. The interface and HTTP API are contained entirely in the standalone `craft-compositor-cli` package. No ComposeCraft GUI or engine changes are necessary.

## Script lifetime (CORE-R69)

`--server` owns one in-memory `Graph` and `ProjectSettings`, created after reading `--script` once at startup. A render uses a clone of this graph, allowing per-request `override` values and fallback Viewer preview Writer to remain temporary. Closing or reopening the web page, selecting frames, and changing the underlying JSON on disk **do not** trigger script loading or filesystem modification checks. `POST <endpoint>/reload` is the only operation that rereads the JSON during that server session; its response contains the latest project settings. A failed reload retains the previous graph, settings and preview images. Successful reload clears previews and updates the timeline. The browser button starts a new render once explicit reload succeeds. These rules concern the **script JSON**; source images, media or Writer output files can still be accessed by the rendering pipeline as needed. `PacketExecutor` and frame rendering caches are independent of this script lifetime: CORE-R69 does not promise cross-request render cache reuse.
