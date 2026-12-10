# CORE-R71 — documentation consolidation and CLI port usage

- **Baseline:** CORE-R70 source (2026-12-10). **Change type:** documentation and synchronized revision label; no rendering, CLI parsing, wire protocol, node model, or serialization behavior change.
- `--bind HOST:PORT` is the existing server TCP binding option. Example `--bind 127.0.0.1:9000` and browser `http://127.0.0.1:9000/render`. `--endpoint` controls only the URL path; there is no `--port` flag. Documented restart requirement, loopback-only recommendation and port-in-use troubleshooting.
- Consolidated current package boundary, HTTP lifecycle, manual script reload, per-request overrides, temporary Viewer fallback, virtual image/download endpoints and memory-buffer ownership, diagnostics/ROI behavior, particle caching, temporal Push/Pull, and consumer version updates.
- Added a source-derived `NodeOp` inventory and separated current references from the historic Natron catalog, extraction notes, proposed agent/socket transports and other design-only documents.
- Added a release acceptance matrix distinguishing the verified R68 Windows test run (release failed due to locked EXE) from the unverified R69/R70 changes.
- Root `REVISION` and runtime `SOURCE_REVISION` both advanced to `CRAFT-COMPOSITOR-CORE-R71`, respecting the repository's equality regression test and the publishing script. Frozen `composition-core::SOURCE_REVISION` deliberately unchanged.
- This documentation revision should be validated locally before commit/push. No new Rust test run or Windows GUI/HTTP smoke test was executed in the authoring environment.
