# Internal Write-to-memory API (CORE-R70; maintained in R71 docs)

The Write node itself and its serialized `NodeOp::Write` format are unchanged. A Rust host can request the **same rendering and encoded image file format** through a separate internal execution path without a filesystem output. This is an embedding API, not a new graph node, CLI flag, or GUI control.

## Contract

1. Prepare the graph and Writer with `composecraft_runtime::io_pipeline::prepare(graph, settings, writer_id, frame)`.
2. Create `composition_engine::PacketExecutor::with_context(prepared.clone(), source, ExecutionContext::MemoryExport)`.
3. Call `composecraft_runtime::io_pipeline::render_to_memory(&executor, &prepared, writer_id, frame)`.
4. The result is `MemoryRender { bands, image: Option<EncodedFrame> }`. `EncodedFrame` contains owned encoded bytes, the output dimensions, and the media type. The caller owns the buffer after return; no file handle or Writer path is created.

`MemoryExport` uses the same Write frame eligibility, full-canvas stripe processing, Writer fitting, crop metadata, linear-to-file color encoding and output format selected by the Writer filename extension. PNG, JPEG, BMP, TIFF, TGA, WebP and EXR use the existing image encoders. For out-of-range or skipped frames, `bands == 0` and `image == None`; for a scheduled frame, incomplete output is an error rather than a partial file. Cancellation and failed stripes abort the current collection. `FileSink` and `MemorySink` share the same stripe collection and frame assembly; `MemorySink` never calls directory creation or filesystem writes.

The memory helper requires `ExecutionContext::MemoryExport` and the ordinary `write_frame_at` / `render_to_disk` path remains guarded by `ExecutionContext::DiskExport`. Preview-only Writer requests retain their distinct `ExecutionContext::Preview` path. This prevents accidental routing of the memory job through an ordinary file Writer.

`MemorySink` collects completed strips for the selected Write node into one encoded frame. Buffers are owned by the caller after `take`; the API is an **internal Rust embedding capability**, not an HTTP server or a persistent session store. A caller implementing its own service must manage buffer lifetime, concurrency, cancellation and resource limits.

The `EncodedFrame` is an encoded **virtual file**, not a raw floating-point plane. It has the same format, crop dimensions, alpha behavior and raster content as the selected file Writer output. Future applications that require native RGBA32F rather than encoded file bytes should use the existing typed packet / render APIs instead of decoding a lossy format.

## HTTP client behavior

`craft-compositor_cli.exe --server` uses `MemoryExport` for all enabled renderable Writers and its temporary connected-Viewer fallback. Every output receives a `memory://` identifier, browser preview URL when supported, and an in-memory download URL for other formats. Neither a new disk image nor a temporary PNG is produced by HTTP rendering. Previous virtual files are replaced on the next successful frame render; browser routes return bytes from `WebState`, not disk paths. No independent file history or multiple-client namespace is maintained. Each HTTP render uses a new executor; memory output does not imply cross-request ROI or frame-cache retention. The script itself is loaded once and reloaded only by `POST /render/reload`.

The one-shot `--render` command **still writes files**, unchanged. The explicit `--stats PATH` option also continues to write the requested JSON diagnostics file; source Readers can read input assets as usual. No automatic file export has been added to the GUI.

## Verification

Added tests exercise multi-band output, PNG/JPEG/TIFF decoded parity with disk Write, no directory creation before memory output, incorrect context rejection, virtual filename/frame-number substitution, repeated frame requests without file output, and temporary Viewer fallback. These tests require local `cargo test --workspace --jobs 8`; none can be treated as passed until a real Rust build is run.
