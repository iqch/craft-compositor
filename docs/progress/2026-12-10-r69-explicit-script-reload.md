# Craft Compositor CORE-R69 — explicit script reload

Baseline: CORE-R68. Independent CLI only; no engine or document format change.

## Diagnosis

The server loaded the JSON script at startup for `ProjectSettings`, but `render_frame()` called `load_graph(&options.script)` for **every** HTTP render, rereading and parsing the file every time. The server did **not** watch file modification time; it reloaded unconditionally. Each HTTP render also created an ephemeral graph for `--override` and Viewer-to-Writer preview.

## Resolution

- The CLI server's `WebState` holds one validated `Graph` and `ProjectSettings` from startup.
- Per-frame requests clone the already-loaded graph only in memory. They apply overrides to the clone; no script read or file-change poll occurs.
- `POST <endpoint>/reload` explicitly rereads and validates the original `--script` path. Replacement is atomic on success; on failure the previous graph/settings/previews remain available. The route returns JSON configuration on success.
- Browser `Reload script` button invokes that endpoint and rerenders the selected frame only after successful explicit reload. Timeline settings update from the reloaded project.
- CLI one-shot `--render` mode loads and validates once before rendering.
- Compatibility: all prior endpoints, JSON overrides, CSS and independent `craft-compositor_cli.exe` remain supported. No new dependencies.

Important: this governs only the **script JSON** lifetime. Source media may still be read while rendering; Writer outputs are written per frame. The compositor's per-render `PacketExecutor` is still created as needed; cross-request packet caching is not introduced here.

## Regression tests

- Loaded server settings remain unchanged after the JSON file is replaced, until explicit `reload_script`.
- Successful reload updates settings; malformed later file leaves existing state intact.
- After the file is deleted, rendering can still inspect the loaded graph without reopening the script.
- Per-render override changes a cloned graph, not the original; web console contains Reload Script control.

## Verification

Source diff checked against R68 / R67 CLI contents; JavaScript syntax checked with `node --check`, archive CRC to be verified. Rust/Cargo unavailable in this environment: tests and Windows runtime behavior **not executed**. Do not confuse this with the user's earlier successful CORE-R68 Cargo test run.
