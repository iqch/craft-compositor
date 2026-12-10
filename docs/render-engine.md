**Historical design record.** Scheduling and Writer behavior have changed since this article: read [current architecture](current-architecture.md), [parallel ROI rendering](parallel-rendering.md), [memory Write](memory-write.md) and [verification](verification.md) for the current CORE-R70 contract.

> **R64 current implementation note:** historical plans and `composecraft-render` paths below describe earlier stages. The current executor is `composition-engine::PacketExecutor`, with `composecraft-runtime` providing shared render I/O. `craft-compositor-cli` is an independent client, not part of the runtime. See [current architecture](current-architecture.md), [CLI](cli.md), [channel packets](packet-channels.md) and [diagnostics](node-diagnostics.md).

> **Current status — 2026-11-27 (CORE-R17):** The active pull paths are sequential. The existing worker-count setting does not yet control a parallel ROI scheduler. The approved [parallel ROI rendering architecture](parallel-rendering.md) supersedes earlier scheduling plans and is targeted for CORE-R18; it is not implemented yet. The following sections are retained as historical design/migration records, not a description of current concurrency or current consumer paths.

# Current migration, 2026-11-22

The code formerly in `composecraft-render` now belongs to `crates/composition-engine`; `composecraft-render` remains a pure re-export crate for compatibility. `composition-engine::RenderEngine::submit` takes an immutable prepared graph with all render settings embedded, plus a `RegionSource` for pixels. `composition-engine::render_prepared` is the synchronous headless entrypoint. Old call signatures remain available during migration only. `composition-core` owns the normalized script and the graph evaluator. The historical milestones and unimplemented ROI/OFX limitations below remain applicable.

---

# Progressive renderer and standalone library

## Architecture decision — 2026-11-21

Natron's render engine is an independent Rust crate, `crates/composecraft-render`. This is a separate **Cargo library** but not yet a separate Git repository. A GUI process and a headless application consume the same crate; PhotoCraft will consume the same version when its Composition FX adapter is connected. No UI, Python interpreter, network listener, application command registry or filesystem policy belongs in `composecraft-render`.

`compositor-core` remains the reusable graph schema and elementary pixel evaluator. `composecraft-render` owns image region planning, scheduling, cancellation, progressive outputs and, in later iterations, tile caches and dependency scheduling. `composecraft-ofx` is the optional plugin execution adapter. The application's host layer owns document IO, path expansion, authorization, process lifetime and GUI-specific presentation. Eventually `composecraft-render` and `compositor-core` may be published together as a separate Git workspace; consumers should pin the same Git revision. No project restructuring is needed just to compile the library.

## Render contract

- Input: immutable graph snapshot, output NodeId, canvas extent, source pixels or `RegionSource`, render settings and revision.
- Canonical coordinate system: integer pixel coordinates with origin at the top-left; output is float linear premultiplied RGBA. Pixel storage is row-major.
- A `RegionSource` supplies exactly the requested region, not a result for the entire frame. The included `FrameSources` implementation adapts already resident full images; future disk Reader and PhotoCraft layers should implement true region acquisition.
- Default work unit: 16 scanlines, full output width. The final work unit can be shorter. Regions are evaluated from the graph for each requested stripe, **not extracted from a precomputed final frame**.
- Parallel execution: neighboring independent stripes are processed concurrently. The initial scheduler runs bounded batches of worker threads and yields stripes top to bottom. This bounds in-flight memory; a reusable worker pool and dependency-aware work stealing will replace per-batch thread spawning as the graph becomes more sophisticated.
- Each result includes its graph revision and exact region. A new submission increments the generation and cancels obsolete work between stripes. Consumers must also discard results with an outdated revision.
- Progressive presentation: Viewer updates the indicated rectangle as it arrives. PhotoCraft updates the same rectangle on the layer Composition cache; neither consumer waits for an entire frame to be ready.
- Headless execution: `cargo run -p composecraft-render --example scanlines` demonstrates the event stream without starting egui or Python.

## Implemented first step

`RenderOptions`, `RegionSource`, `FrameSources`, `RenderEngine`, `RenderStream`, `RenderStripe` and `RenderEvent` are implemented. The library processes existing pixel-local Rust nodes (Solid, Background, Invert, Exposure, Grade, ColorCorrect, Merge, pass-through/output and placeholders) and graph bypass. Unit tests compare striped output against the existing whole-frame renderer, verify stripe ordering, cancellation and the no-GUI entry point. The library is included in Natron's Cargo workspace.

The first step is **not yet connected to Natron's GUI Viewer or Write queue**. Existing application paths still use their earlier whole-frame render entry points. Likewise, it has **not yet been linked into PhotoCraft**. The API is ready for those adapters, which must be integrated and tested before claiming that the product uses progressive rendering.

## Image-effect correctness and ROI expansion

Pixel-local nodes require exactly the requested stripe. Spatial filters such as blur, sharpen, transforms, sampling, resampling and tracking require upstream **expanded regions**, sometimes nonrectangular dependencies and boundary conditions. A temporal node requests frames outside the current frame. These are graph dependencies, not reasons to calculate the entire output raster by default.

The next scheduler phase introduces a `RenderPlan` with per-node `required_input_regions(output_region, time)` and `can_render_region` capabilities. Tile caches must key by graph revision, node ID, output index, time, region, channel layout, color profile and quality. A node that cannot process a requested region must declare a full-frame dependency explicitly; the scheduler must not silently give wrong pixels. GPU kernels will receive the same region contract.

### OpenFX

OpenFX currently uses a full-frame RGBA float callback. The new stripe renderer rejects **reachable active OFX nodes** with an explicit tile-adapter error instead of rendering a 16-row surrogate as if it were a full project frame. The next OFX host stage must support RoD/RoI actions, render windows, tiles, clip image rectangles, temporal clip requests and correctly negotiated image properties. Only after these are supported and verified should the adapter implement the tile interface. OFX plugins may require serialized rendering if they are not thread-safe; parallelism is a per-instance capability, not an assumption.

## PhotoCraft Composition FX bridge

Each PhotoCraft layer Composition effect stores versioned graph JSON. A session binds the protected host Reader to the layer source and the protected Writer to the layer output; the default Viewer follows the Writer. Other Readers can resolve `$PHC_DOC.<layer-name>` from the owning PhotoCraft document. `$PHC_DOCPATH` expands only when the PhotoCraft document has been saved. The actual raster dimensions are taken from the current layer and can change while a session is active.

A local authenticated session uses one unique Windows loopback TCP port or one unique Unix-domain socket per layer session. Session IDs, allowed methods, message length limits, allowed file roots and the expected peer identity are explicit. The remoting transport carries serialized graph operations and binary image regions with revision, frame, format, dimensions, stride, x/y and payload length. The protocol should use independently framed messages rather than concatenated JSON and raw pixel data. The GUI session can be brought to the foreground without spawning a duplicate process. Closing it commits the latest graph without a save confirmation, while the parent PhotoCraft document retains its normal save/undo semantics.

For each incoming layer revision, increment the render generation and cancel older results. Send completed 16-row stripes asynchronously and accept them only when their revision matches the current FX input/graph. PhotoCraft must not overwrite its original raster: stripes update a separate effect-result cache. The composition graph can also render headlessly inside PhotoCraft through the library, with no Natron executable required unless opening the graph editor.

## Next integration milestones

1. Replace Natron Viewer and Write's synchronous full-frame path with `RenderEngine` events. Keep old full-frame path for plugins not yet tile-capable, but label fallback and expose cancellation/progress. Use a persistent worker pool and one shared render session per viewer/output.
2. Add a host Reader `RegionSource` for decoded/streamed images and PhotoCraft layers. Avoid decoding the same full image for every stripe; support cache budgets and source version invalidation.
3. Introduce region-aware execution contracts for spatial/temporal kernels and the OpenFX tile adapter. Add tests for image neighborhoods, alpha, HDR and time-dependent effects.
4. Connect the PhotoCraft document FX model, its raster compositor and command bus to `composecraft-render` without depending on Natron GUI. Add both application patches in separate archives.
5. Add cross-process IPC for editor sessions, protected Reader/Writer, graph streaming, asynchronous 16-row output delivery and robust process/session cleanup. Test rapid edits, document resizing, failure/restart and out-of-order/stale stripe handling.
6. Once APIs stabilize, publish an independent `compositor` Rust workspace and pin revisions in Natron/PhotoCraft. Keep a shared conformance test fixture for both consumers.

## Verification instructions

On Windows run `scripts\build\build.cmd rebuild`, `scripts\build\build.cmd test` and `cargo run -p composecraft-render --example scanlines` from the project root. Verify that 360 lines produce stripes at y=0,16,...,352, with the last stripe eight rows high. Confirm a new revision cancels old work. Do not report runtime success until these tests are actually executed.
