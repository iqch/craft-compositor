# Craft Compositor CORE-R66 — standalone CLI browser render console

Date: 2026-12-09, Europe/Chisinau.
Base: CORE-R65 (already confirmed on Windows to pass cargo check, workspace tests and release compile; its publication step failed separately due to ignored scripts pathspec).

## Delivery

`craft-compositor_cli.exe --server` is extended with a dark, self-contained one-page browser interface, automatic frame renders, optional `--css PATH`, output tabs and statistics table. Implementation stays inside `crates/craft-compositor-cli` and does not alter the renderer, graph format, CLI distribution model or render algorithms.

Changes:
- `REVISION` and `crates/composecraft-runtime/src/lib.rs`: R66 label.
- `crates/craft-compositor-cli/src/lib.rs`: CSS CLI argument, browser SPA routes, per-Writer preview and diagnostics JSON, HTML shell, smoke test.
- `crates/craft-compositor-cli/src/web/default.css`: default dark theme with compact striped table, sticky headers and responsive layout.
- `crates/craft-compositor-cli/src/web/app.js`: timeline, initial render, automatic frame selection, output switching, statistics.
- `docs/cli.md`: updated HTTP UI documentation.
- this progress file.

All outputs in the Writer list are represented as tabs; image-previewable results have dedicated indexed `/image/N` routes. Legacy `/image` and POST JSON fields are retained. CSS is delivered from a same-origin endpoint and is embedded into the executable via `include_str!`. Optional custom CSS is loaded at server startup and appended to the default style.

## Compatibility and limits

- No changes to `composition-engine`, node operations or pixel compositing.
- The server remains sequential, local and unauthenticated; bind to loopback.
- `--render` prints the same structured JSON and renders enabled Writers as before.
- `--endpoint` paths remain configurable.
- Browser-only CSS cannot alter the rendered pixel data.

## Verification

Static checks of generated files and JavaScript syntax were performed. Full Rust/Cargo build, Windows HTTP smoke test and GUI behavior remain unverified in this environment.
