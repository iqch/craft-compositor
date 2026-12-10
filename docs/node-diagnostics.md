# Per-node evaluation diagnostics (R61+)

## Engine data and scope

`composition-engine::PacketExecutor` exposes opt-in diagnostics through `with_node_diagnostics(true)` and `node_diagnostics()`. Counts are grouped by **frame and NodeId**. They distinguish:

- `executions`: real evaluations of the node, rather than requests fulfilled from cache;
- `cache_hits`: cached packet reuse;
- `inclusive_ns`: accumulated elapsed nanoseconds for node evaluation (also reportable as milliseconds).

`inclusive_ns` is **inclusive elapsed time**, not exclusive CPU time. If a node evaluates or waits for upstream work, its duration may include that upstream time. Summing all nodes' inclusive times can therefore exceed total wall time. Counters diagnose duplicate execution, costly branches and cache effectiveness; they are not a complete allocation/copy profiler.

Diagnostics are opt-in to avoid recording timers on every ordinary evaluation. They do not modify graph computation. Separate executors/render requests may have distinct counter lifetimes; reports should identify their frame and render session.

## ComposeCraft UI

Set the environment variable before launching the ComposeCraft GUI:

```powershell
$env:COMPOSECRAFT_NODE_DIAGNOSTICS = 'ON'
```

The node graph then shows compact per-node values such as `5×  250.000 ms  cache 12`, reflecting execution count, cumulative inclusive milliseconds and cache hits for the selected/current frame. Without the exact `ON` value (case-insensitive), normal per-node diagnostic display is disabled. The variable belongs to **ComposeCraft UI**, not to the shared library or AniCraft.

## Standalone CLI and HTTP

The independent `craft-compositor_cli.exe` enables diagnostics in its own `PacketExecutor`, regardless of the GUI environment variable. `--stats PATH` writes the JSON report and the CLI also prints it in render mode. HTTP POST responds with `diagnostics` and optional `image_url`; GET with a frame displays statistics beside the rendered image.

Representative shape (numbers illustrative, not a measured benchmark):

```json
{
  "frame": 24,
  "elapsed_ms": 250.0,
  "engine": "CRAFT-COMPOSITOR-CORE-R70",
  "writers": [{"id": 11, "node": "Write", "file": "D:/renders/0024.png", "bands": 68}],
  "nodes": [
    {"id": 9, "name": "Particle Emit", "executions": 1, "cache_hits": 2, "inclusive_ns": 2500000, "inclusive_ms": 2.5}
  ]
}
```

`nodes` is a per-frame aggregation across Writers evaluated by this request. The current CLI creates a **new executor for each Writer**, then sums that Writer's frame counters. Therefore an expensive branch shared by two Writers may execute in two executors and be counted twice; this is real repeated work, not necessarily one executor failing to cache. `elapsed_ms` measures the full request. With `--stats` in HTTP server mode, each request writes the current report to the configured path (it can overwrite the previous report); arrange distinct paths externally if you need a time-series archive.

## Interpreting slow feedback

For Pull → Particle Emit → Particle Simulate → Push, inspect per-frame `executions` for each producer and `cache_hits`. The R60 temporal cache stores full packets for ROI reuse even when `Push.max_frames=1`, avoids repeated branch-scope hashing per tile, and no longer forces all independent raster stripes to run with one worker simply because the graph contains feedback. A high number of evaluations for the same node/frame remains evidence to investigate; it is not cured by labeling all channels dirty or copying raster payloads.

The CLI currently does not output separate allocator metrics or per-channel pixel-copy counts. A zero-copy packet design reduces unnecessary array duplication, but performance conclusions still require measured renders on real projects.

## CORE-R65 / CC-R138: feedback scheduling and GUI counter lifetime

A normal 640×360 preview with `stripe_rows=16` requires 23 distinct ROI band requests. These are **not** necessarily 23 complete frame renders. For full-canvas feedback branches containing both Push and Pull and no more than 4,194,304 pixels, CORE-R65 instead evaluates a single full-image region; other branches keep their independent parallel bands. This reduces redundant work even though it may use fewer concurrent jobs at the top level for this particular branch.

CC-R138 resets the shared GUI per-frame statistics when a new Viewer render job starts. Counts now usually represent the latest Viewer job, not every job ever rendered at that frame during the process lifetime. The reset does not assign an isolated per-job stats namespace; overlapping jobs for the same frame may still contribute. The independent CLI continues to use its own executor diagnostics and has no new dependency on the GUI.

## CORE-R67–R70 / ComposeCraft integration (current)

A Write performing 136 independent image bands may legitimately report ~136 `Particle Render` executions; rasterizing 136 different ROI regions is not a 136-fold full simulation. For **particle-only** (no raster) input packets, CORE-R67 canonicalizes Particle Render's particle-data dependency and caches Emit/Simulate output independent of the requested band. If the particle stages also carry raster, the cache must retain ROI identity for correctness. A local dirty mark invalidates that shared particle-only cache as a whole.

The GUI's playback/Viewer statistic lifetime and its Diagnostics timeline dock are managed by **ComposeCraft** source revisions, not by `craft-compositor-cli`. The independent CLI always enables its own executor diagnostics and returns a report per render. It does not keep a persistent per-frame diagnostic history for all prior HTTP requests. `inclusive_ms` counts upstream time and should never be treated as exclusive cost of the named kernel.
