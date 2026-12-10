**Historical transport/agent proposal (not the current API).** This article contains superseded concepts such as `compositor-core`, `composecraft-automation`, remote socket frame streams and old image-format claims. The implemented CORE-R70 APIs are [current architecture](current-architecture.md), [memory Write](memory-write.md), and the **separate** [CLI HTTP server](cli.md). `MemoryExport` is an internal Rust execution path for encoded Writer output; it is **not** the planned authenticated socket-frame protocol.

> **CORE-R64 boundary note (historical):** the older transport/agent proposal below is retained for history and must not be treated as a description of the standalone HTTP render client. HTTP `/render` is implemented solely by the separate `craft-compositor-cli` crate; no HTTP listener or file-system override mechanism is part of the engine runtime. `Write.renderable` defaults to false and controls automatic CLI Writer selection. See [CLI](cli.md) for its exact API, limits and security caveats.

# Read / Write transport plan

## Principle

Read and Write are user-visible Natron-compatible nodes. The evaluator in `compositor-core` receives and produces `Frame` objects; it must not know whether frames came from files, agents, a socket, or a host such as PhotoCraft. The transport boundary is owned by `composecraft-automation`, not by `compositor-core` or GUI code.

## Implemented in the current patch

| Feature | Current implementation |
|---|---|
| Read images | PNG or JPEG file, still file or numbered sequence using `####` / `%04d` |
| Read time controls | `first_frame`, `last_frame`, `before`, `after` with Hold, Loop, Bounce, Black, Error |
| Write images | PNG output and numbered PNG sequences using Write node range and increment |
| Color pipeline | Convert 8-bit sRGB file data into linear float premultiplied RGBA; export linear RGB to 8-bit sRGB PNG |
| Agent commands | `graph.add`, `graph.set_op`, `graph.connect`, `render.enqueue`, `render.start`, `render.jobs`, `render.execute` via Python or headless JSON-lines |
| Local live control | Authenticated loopback JSON-lines, restricted to non-filesystem graph methods in this version |
| Socket frame streams | **Not implemented. Planned contract below** |

Source dimensions currently embed into the configured project dimensions: image pixels outside the source bounds remain transparent black. Resampling, color-management metadata, EXR/OCIO, deep images, proxy rendering, ROI and tile scheduling are not implemented. The present Grade and ColorCorrect are initial approximations, not OFX-equivalent plugins.

## Transport-neutral API to implement

Before adding socket frames, introduce `FrameSource` and `FrameSink` interfaces within the automation layer. Their planned operations are `describe`, `read(frame, region, format)`, `write(frame, region, format, payload)`, and `close`. Register implementations under typed descriptors rather than relying on magic strings in `Read.filename` or `Write.filename`. Persist explicit `source` and `sink` descriptors with a compatibility mapping for existing file-path JSON. The shared engine will continue to accept `HashMap<NodeId, Arc<Frame>>` and return `Frame` without remote awareness.

Suggested descriptors: `file` (authorized disk paths), `session_buffer` (agent-supplied shared frame), and `socket_stream` (authenticated connection + stream ID). PhotoCraft will provide a host-backed frame source and a result sink through the same interfaces.

## Proposed frame channel, not yet supported

Use a versioned session protocol with an authenticated JSON-lines control channel and a separate length-prefixed binary frame channel. The controls will include `io.open`, `io.close`, `io.frame.pull`, `io.frame.push`, `io.stream.status` and cancellation. Responses will identify request ID, stream ID, frame number, region, dimensions, byte length and checksum. Binary frames use explicit row stride, channel order RGBA, little-endian float32, linear premultiplied channels, and bounded payload size. A stream is associated with a specific node ID and direction, so one agent cannot accidentally deliver frames to another project's nodes.

A producer must negotiate format, frame bounds and maximum in-flight frames before transferring data. The receiver acknowledges accepted frames, applies backpressure and rejects over-budget payloads. Retries, per-stream leases, session-close behaviour, read/write root permissions and explicit ownership of buffers must be tested before a socket stream can be enabled. The same transport API should support local loopback and controlled remote bridges in the future; **the currently implemented socket is for control commands only, not pixels**.

## Security requirements

File access must be guarded by authorized read/write roots, and socket streams must require explicit scoped capabilities and authentication. The current remote command handler intentionally rejects project file operations, render execution and creation of file-backed Read/Write nodes. Do not remove these restrictions merely to make remote rendering pass a quick test. Implement path sandboxing, per-command capabilities and explicit frame-transfer budgets first.

## Verification examples

- GUI: Create Background → Grade → Viewer and separately Background → Write. Set Write filename to `renders/comp.####.png`, queue and start a render.
- Headless: Create a Read using `graph.add`, use `render.inspect`, create a Write, enqueue and run `render.execute`.
- Python: `natron.execute("render.jobs")` uses the same controller; no separate Python evaluator.
- Socket: Authenticate first and query `document.inspect`; frame streaming remains unavailable until the separate protocol is implemented.

## Update: initial native format family and sequence resolution (2026-11-21)

The file-backed implementation now enables initial JPG/JPEG, PNG, TIF/TIFF, BMP, TGA, WebP, and EXR image I/O. Decode promotes pixels to float RGBA; LDR samples receive an sRGB-like conversion and floating EXR values are treated as linear. Write uses float RGBA for EXR; JPG excludes alpha, and the remaining supported families use 8-bit output. This is not a full color-managed Natron/OCIO pipeline. These are fixed current defaults: user-configurable output type, bit depth and compression will be designed later, not in R12.

`resolve_frame_filename` handles `####`, `%d`, `%04d`, `%v` and `%V`. The file dialog may discover neighboring numbered frames and produce a `#` sequence. `%v` and `%V` resolve to the left view only until View support is modeled explicitly. Path substitution currently does not implement custom project variables, environment expansion or arbitrary Python expressions.

The transport-neutral agent/socket frame source and sink protocol from this document remains **a proposal**, not a delivered capability. Do not confuse the UI native file picker with remote file-system authorization.

## R12 image file format verification (2026-11-23)

The file adapter's tested-source path now selects decoders explicitly by extension. Writer output is 8-bit for PNG, JPEG, BMP, TGA and lossless WebP, 16-bit for TIFF and float32 RGBA for OpenEXR. The current EXR implementation covers simple RGBA images, not multilayer/deep EXR or custom data/display windows. Embedded color profiles and OCIO transforms are not interpreted by this adapter. The `oiio` Rust crate can provide a future optional native-backed adapter once its OIIO 3.1 development/runtime installation and Windows DLL packaging are designed and validated. See `docs/progress/2026-11-23-raster-io-formats.md`.
