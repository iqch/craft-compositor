# CORE-R70: Write as memory-backed virtual file

- Adds `ExecutionContext::MemoryExport`, a separate `PacketExecutor::write_memory_frame_at`, and `MemorySink` in `composition-io-files`, with the same stripe/crop/format collection as `FileSink`.
- Adds `io_pipeline::render_to_memory` returning `MemoryRender` and optional owned `EncodedFrame` (bytes, dimensions, MIME type).
- `craft-compositor_cli.exe --server` uses memory export instead of writing and reopening disk files. Last rendered virtual outputs are served from WebState via `/render/image/N` and `/render/download/N`. Browser console adds a download link per output; non-browser image formats are still accessible as downloads.
- Viewer fallback is in-memory; no temp filename in the OS temp directory. Filenames in the JSON diagnostics report are virtual `memory://...` URIs. One-shot `--render` retains disk output semantics. `--stats` is an explicitly requested separate JSON file and is not a Writer render output.
- Read-once-until-reload script semantics from CORE-R69 are retained.
- Existing node graph, project JSON, serialized Writer and regular file export behavior are unchanged.
- Added behavioral tests; Cargo/Rust toolchain is not present in the generation environment, so compilation and execution require the user's Windows build.
