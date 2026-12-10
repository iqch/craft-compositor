> **CORE-R64 update note (historical):** the approved historical scheduling design below predates R60 temporal full-packet reuse. R60 restored parallel independent raster stripes even for graphs with Push/Pull, while full-frame temporal feedback is evaluated/reused separately. See [R60 progress](progress/2026-12-09-r60-temporal-render-performance.md), [particle feedback](particles.md), and [node diagnostics](node-diagnostics.md).

# Parallel ROI rendering — approved architecture

Decision date: 2026-11-27. Baseline: craft-compositor CORE-R17 (`cc.09.zip`).
Status: **approved design; not implemented or benchmarked in CORE-R17.** Target first implementation: CORE-R18. This document supersedes the historical scheduler assumptions in `render-engine.md`; it does not change the current API or promise that a particular worker count is achieved.

## 1. Baseline and scope

Craft Compositor owns the reusable GUI-independent scheduling implementation. ComposeCraft (Viewer, Writer, headless/CLI), AniCraft (embedded FX and native branch rendering), and future consumers use it. Do not duplicate rendering logic in consumer repositories or add GUI, IPC, Python or document policy to the library.

CORE-R17 already exposes `RenderSettings.workers` and `RenderOptions.workers` (default 4, accepted 1–32) and `stripe_rows` (default 16). The active pull paths do not use the worker count for scheduling. This is not a statement that every dependency or plugin is single-threaded.

| Current entry point / subsystem | Observed baseline |
| --- | --- |
| `composition-engine/src/pull.rs`: `render_prepared_pull_with_context`, `submit_pull_with_context` | Sequential stripe loops; the latter runs on one background coordinator thread. |
| `composition-engine/src/lib.rs`: `render_stripes` | Sequential stripes. |
| `PacketExecutor::preview_write_frame_at`, `write_with_context` | Sequential Writer regions. |
| `composecraft-runtime/src/io_pipeline.rs`: `display_with_area` | One full project-sized ROI, then crop for display. |
| `composecraft-runtime/src/lib.rs`: `render_branch` | One full native ROI, preserving the output port and native raster size. |
| `PacketExecutor::mark_output_dirty`, `evaluate` | A shared generation is used for invalidation/cancellation; Writer progress currently advances it per stripe. |
| `composition-io-files`: `FileSource::load_path` | Global Reader cache mutex held across file decode. |
| `composition-node-basic/src/nurbs_raster.rs` | Prepared geometry cache; duplicate preparation on concurrent misses is possible; raster requests already use `threads: 1`. |
| `composecraft-ofx`, `composition-node-ofx` | Native calls globally serialized; C MultiThreadSuite runs callbacks sequentially and reports one CPU; non-tiled full-frame results cached via `OnceLock`. |

## 2. Scheduling and ownership

Use ROI parallelism first; independent graph branches and independent frames are subsequent optimizations. One bounded reusable CPU pool per process, supplied by the library by default or shared/injected by a host. All top-level render sessions, including different embedded effects, compete within the same budget. The pool is not recreated per node, stripe, frame, Viewer or Writer. Cross-process CPU coordination is outside this first phase.

A session captures immutable `PreparedGraph`, source snapshot/identity, output node and port, `EvaluationContext` (frame), canvas/format and relevant quality/color state, and a cancellation token plus a unique job identity. One shared `PacketExecutor` and cache for the stripes of a session (and compatible requests where safe). Do not share cache entries between incompatible graphs, source states or evaluation contexts. Preparation may be shared separately across sessions by valid keys.

Partition the requested rectangle into nonoverlapping horizontal bands initially. Keep global ROI origin and native canvas unchanged. For 1920×1080 with 16 rows there are 68 bands (last band 8 rows). Each available worker takes another band dynamically, pulling only the required upstream regions. A result carries its job/revision, frame, output, ROI, pixel/packet metadata and completion state. Workers never publish GUI state, write external sinks or mutate the source document directly.

A coordinator assembles output by coordinates and emits progress, handles errors and finalization. Computation can finish out of order; existing ordered `RenderStream` and ordered sink contracts must be preserved with a bounded reorder window. New coordinate-addressed consumers may accept out-of-order results explicitly. The queue, pending results, reorder window and live memory must be bounded; apply backpressure before scheduling more jobs. Include full-frame fallback buffers and cache references in memory accounting; bound expensive operations separately when necessary. A synchronous caller can receive a complete `Frame` without changing its public call signature.

Priority policy: favor current interactive Viewer work; allow Writer progress and avoid starvation. Cancellation and supersession are session-local, except for actual shared source invalidation. One Viewer must not cancel an unrelated Writer or another document. A worker must never block waiting for child jobs queued to the same exhausted pool: recurse upstream inline in phase 1; for future nested/branch work use cooperative execution or a serial fallback. A coordinator may wait outside the worker pool, but cannot hold cache/sink/host locks during the wait.

## 3. Node capability and ROI contract

Parallel eligibility must be explicit and conservative; `Send + Sync` alone does not guarantee semantic thread safety or correct regional rendering. Represent independent ROI evaluation, ROI mapping/halo, shared preparation, full-frame fallback and serialized external execution as capabilities (exact Rust API to be designed). Unknown kernels fall back to a safe execution path rather than returning incorrect tiles.

| Node family | Policy |
| --- | --- |
| Invert, Exposure, Grade, ColorCorrect | Pixel-local, same input ROI. |
| Solid, Background, Checkerboard, Ramp | Generate/request only the assigned ROI with global coordinates. |
| Merge, Over | Pull required regions of both inputs, preserve format selection, swap and blend semantics. |
| Crop | Preserve global bounds and transparent outside behavior. |
| Pan, Fit | Map output ROI to input coordinates including interpolation support and border rules. |
| Shape, PolyCurve, CurveRegion (Region), SdfMeta (SDF Meta) | Share immutable prepared geometry/field, rasterize independent ROIs. Independent geometry ports remain data outputs, not tiled raster requests. |
| Reader | Share immutable decoded raster, return requested regions. |
| Container | Preserve output/port mapping, use safe fallback until internal executor and full input materialization can be shared. No new nested pool. |
| OFX | Respect tile support and render thread safety independently; serialized native rendering initially. |
| Future spatial filters | Expand input by kernel support (halo), calculate only requested output pixels. |
| Future global effects | Single shared analysis/reduction (e.g. histogram), then independent ROI shading; full-frame fallback if necessary. |
| Future temporal effects | Pull explicit neighboring frame dependencies, with correct time/source cache keys. |

For example, output rows 64–79 of a radius-10 blur require input rows 54–89 inclusive, clipped/extended according to its border policy. Do not treat a stripe as a new image or reset coordinates, NDC, transforms or kernel support. Maintain linear premultiplied RGBA32F, HDR, alpha, raster-info, format, native dimensions, crop bounds, dirty channel and auxiliary geometry/data channels. Crop metadata is global; reconcile metadata across bands according to the node contract (not a blind union of stripe-local crops). Do not crop each stripe independently and concatenate it. Preserve native branch size limits, project/Writer size rules and bypass behavior.

## 4. Cache, invalidation and Writer transaction

Separate input validity, job cancellation, and output-progress notification. Current `write_region_frame` / `preview_write_region_frame` call `mark_output_dirty`, which increments `PacketExecutor.generation`; neighboring evaluations using the old generation can fail. Simply parallelizing the existing Writer loop is incorrect.

- Capture graph/source version and job identity once per render. Separate actual source/graph invalidation from publication of committed Writer pixels. Preserve dirty timestamps, subscriptions and downstream cache invalidation. Do not drop invalidation to gain performance.
- Associate Writer preview/progress with Writer, frame, native size, input revision and job identity (not just node ID). Distinguish computing a stripe from committing it. Workers compute, one coordinator validates and writes/publishes. Preview-only execution must not touch disk; existing execution-context permissions and frame range/increment rules remain intact.
- Only committed data can become visible; validate identity/version atomically with internal publication. Prevent a stale packet from being inserted after an invalidation (the current check and cache insert are separate). For external writes, serialize commit ownership with cancellation/replacement and use an appropriate sink transaction or staging contract; do not hold engine locks across external I/O or callbacks. A non-cancellable in-flight external operation may finish, but must not be reported as a current result. No completed-file signal for cancelled/failed jobs.
- Upstream computations for other stripes of the same Writer job must not be cancelled by progress. Dependent Viewer/Writer-output reads must see committed pixels; cached dependent evaluations in flight must be rejected or versioned when their dependencies change. Initially conservative downstream invalidation is acceptable. Scope progress to actual output/region/frame where supported.
- Cache keys include or are scoped by graph/source version, node/port, frame, ROI, canvas, format/channel layout, quality and color state as applicable. Keep valid unaffected cached branches. Use single-flight per identical compatible packet/preparation/decoded source key to prevent duplicate expensive work, with error/cancel cleanup and no locks held across recursive evaluation. Avoid waiting cycles. Keep current packet cache budgets and explicit limits; tune from measurements.
- For file export, compute ROI concurrently but call `ExternalSink` serially under its contract. Assemble a complete frame, then encode/finalize once (PNG, TIFF, EXR etc. only as supported by the actual sink; no new formats implied). Later overlap encoding and next-frame work only with a separate bounded budget. Preserve existing direct region-write semantics; do not imply arbitrary sinks can roll back without support.

## 5. Consumer paths and lifetime

Viewer: use the same scheduling layer for synchronous display and optional progressive updates. Keep display crop/area and frame selection. Progressive GUI upload belongs on the GUI thread; reject obsolete job/frame/document revision even if a stripe arrived before cancellation. Viewer priority does not alter pixel math. ComposeCraft GUI settings and event consumption are a later consumer delta; do not claim UI controls exist now.

Writer: parallel source evaluation for normal export and preview-only connected Writer. Preserve progress/delay semantics, sink order and completed-frame behavior. A Writer must not race with its own replacement or use mixed frame state.

AniCraft: embedded `render_branch` / layer FX use shared process-wide budget, preserve native output bounds and independent geometry requests. Capture immutable layer/document/frame/FX state; host discards obsolete results. Do not create pools per layer. If called from a host worker, use injected/shared budget or safe inline execution, not a blocking nested pool. Keep embedding and permissions boundary intact.

Cancellation: stop enqueueing and publishing stale work promptly; workers check between regions and at safe kernel boundaries. Dropping a stream or closing an editor must not synchronously join an uninterruptible job on the GUI thread. Outstanding workers own all resources they still access; keep native plugin instances and libraries alive until calls finish. Shutdown clears subscriptions and pending events, wakes blocked coordinators, and reclaims resources safely off GUI thread. No promise of preempting arbitrary native plugin calls. Test repeated close/reopen and application exit; never detach work that still borrows freed host data.

## 6. Craft NURBS, Reader, Container and OFX follow-ups

The CN.004 checkpoint (`checkpoint-nurbs-parallel-rendering-20261127_1925.md`) describes per-call `Request.threads` ceilings, immutable samplers, `PreparedMeta`, and `render_roi`/`render_bands`/`stream_bands`. CN.004 was an unvalidated candidate at that checkpoint; verify the exact published commit and host compatibility before adopting it. Do not require CN.004 for initial compositor parallelism or guess a tag. Its per-call ceiling is not a process-wide CPU budget. Within already scheduled ROI tasks use `threads: 1`, as the existing PolyCurve raster bridge does. Preserve CMS on worker threads and existing premultiplied display-sRGB RGBA8 to linear premultiplied RGBA32F conversion (unassociate nonzero alpha, decode, reassociate; zero alpha has zero RGB). Share prepared curve/region/meta data with single-flight and immutable callbacks; test seam and color parity. Do not nest CN.004 band schedulers inside each compositor band.

Reader: release the global cache mutex before file I/O/decode, single-flight identical source versions, allow independent files concurrently; check file/source identity before inserting, bound decoded raster memory. Container: reuse compatible internal prepared executor and avoid per-stripe full input materialization; maintain nested scope, mappings and cancellation.

OFX: first keep existing native host serialization and full-frame `OnceLock` fallback keyed by node/frame/source generation, verify lifetime, stale-result rejection and memory bounds. Tile capability is not render thread safety. Later implement actual MultiThreadSuite and per-plugin/instance safety policy using OFX declarations and tests; cap callbacks by shared available CPU budget, handle reentrancy without deadlock, preserve render windows and RoD/RoI. Keep unsafe/unknown plugins serialized; do not simply remove the mutex or report more CPUs than can be supplied. OFX-only scenes may not scale initially.

## 7. Proposed settings and rollout

Settings agreed as design targets; exact API/GUI names, serialization and default migration need implementation review. `Render threads`: Auto or 1–32; Auto respects available logical CPUs and host budget. `Viewer threads` and `Writer threads`: Auto or explicit cap under the shared pool. `ROI rows`: retain 16 default; allow tuning. Bound maximum in-flight results by count and bytes. Preserve existing integer workers=4 default and existing serialized documents until Auto representation/default migration is explicitly implemented; do not reinterpret 0 as Auto in current validation. A request for 1 executes serially; smaller jobs may use fewer than requested threads. Keep settings out of file/path/GUI policy.

1. CORE-R18 target: implement shared ROI scheduler and limits, job identity/cancellation, generation/progress split and race-safe packet cache/publication. Connect synchronous and streaming pull, legacy stripe entry, Writer preview/export, display and native branch paths. Add safe eligibility/fallback and tests. Preserve public API, packet and graph contracts. Keep OFX serialized. NURBS single-flight and Reader/Container performance work can follow; any safety blocker must be addressed before enabling affected parallel paths.
2. ComposeCraft consumer delta: bind validated exact core commit, expose thread caps/settings, progressive Viewer consumption and diagnostics; preserve CLI and Writer behavior.
3. AniCraft consumer delta: bind same validated core commit, integrate process budget with layer scheduling and FX lifecycle, check shutdown and visual parity.
4. Further core deltas: optimize Reader/Container/preparation cache, validate CN.004 adoption and actual OFX threading, then consider independent branches and frames. Measure before changing band defaults.

## 8. Acceptance and diagnostics

- Serial reference (workers=1) vs 2/4/8 with same band partition and vs existing full ROI where applicable; exact equality for deterministic integer/pointwise operations and justified tolerance for floating math. Check RGBA, alpha, HDR, native dimensions, crop/offset metadata, independent geometry ports, odd final stripe, Fit/Pan interpolation and boundaries, spatial halo seams, Merge, curves, OFX tile and full-frame paths.
- Instrument active ROI jobs/peak concurrency (show >1 on a sufficiently heavy eligible graph and never exceed effective budget), queued/in-flight bytes, time to first stripe, wall time, cache hits/misses and duplicate preparations/decodes. Include simultaneous Viewer/Writer and multiple AniCraft FX, slow sink/backpressure and workloads dominated by OFX. Do not promise linear speedup.
- Deterministic concurrency tests with barriers: invalidate between evaluate and insert, invalidate during commit, progress while sibling bands compute, concurrent same-key cache miss, error propagation, bounded ordered delivery, cancellation of a stalled consumer, unrelated job survival, new frame/document replacement, no stale publication, safe shutdown with outstanding work. Test worker=1 and very small images. No hangs or mixed frames.
- Run `cargo check --workspace --all-targets`, `cargo test --workspace`, release build (Windows `scripts\build\build.cmd local` for no publication); fix all known warnings/errors before release. Benchmark representative 1080p and 4K graphs at 1/2/4/8 workers, same input/settings. Then test both consumer builds and runtime behavior with exactly the same published core commit. No compilation, benchmark, implementation or publication is claimed by this documentation-only change.
