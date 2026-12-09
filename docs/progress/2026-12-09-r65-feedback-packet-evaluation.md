# Craft Compositor CORE-R65 — temporal feedback, absent fallback, execution diagnostics

Base: supplied `craft-compositor.R64(1).zip`. Revision: `CRAFT-COMPOSITOR-CORE-R65`.

## Reproduced conditions from `pfx(4).json`

The project canvas is 640×360. Its graph contains `Pull(offset=1, source="Push") → Particle Emit → Particle Simulate → Push(max_frames=1, fallback_frame=1)`, plus a Transient Merge into Particle Render and Viewer. The Push Fallback socket is disconnected. `Particle Render` separately declares `fallback_width=1920`, `fallback_height=1080`; those authored renderer options are not synthesized by Push.

The renderer's default 16-row band size produces 23 ROI requests for a 360-row image. A count of 23 executions can therefore represent different pieces of the image, not 23 complete images. However temporal operations always canonicalize their requests to the full canvas, so repeatedly processing them across many bands wastes work. Global GUI counters previously accumulated across render jobs on the same frame.

## Changes

1. A missing Push fallback, nonexistent Pull owner, or unavailable history now yields `Packet::new()` instead of allocating a transparent raster at an invented size. No Point, Particles, Raster or RasterInfo channels are synthesized. The engine still attaches internal dirty/provenance metadata to evaluated packets.
2. At the forced fallback frame with no fallback connection, Push publishes an empty packet **while recording its primary packet** in temporal history. The next frame's Pull can read those actual particle/point/curve data. If a real Fallback socket is connected, previous full-packet merge behavior stays intact. If no primary exists, no history entry is manufactured.
3. A cold Pull requesting a previous frame replays producer frames in order, then reads the **saved temporal packet** instead of treating the producer's forced-frame display output as history. This is essential when forced-frame display output is deliberately empty.
4. Push can use the executor's regular keyed packet cache. Hits are accepted only while the associated temporal history entry still exists; after eviction, the producer can recompute the requested frame. The temporal cache remains constrained by `max_frames`.
5. For an eligible full-canvas raster request of at most 4,194,304 pixels whose graph branch reaches both Push and Pull, the scheduler evaluates one full ROI rather than splitting the feedback graph into tiny bands. Ordinary independent raster branches retain normal parallel ROI scheduling; particle kernels retain existing Rayon parallelism. No worker count is altered for the general renderer or the independent CLI.
6. `PacketExecutor::output_descriptions` does not advertise a raster or particle output from Push at the forced fallback frame without a connected fallback (or when neither input exists). Raster-only consumers still must receive real raster data to display.
7. A per-frame global diagnostics reset API is exposed for the GUI; an independent `PacketExecutor::node_diagnostics()` remains available to CLI callers, unchanged.

## Verification added

- Empty Pull/history packet has no raster or particle channels.
- Forced Push with no fallback emits no pixels and stores true particle history for Pull on the following frame, with same-frame cache reuse.
- Uncached Pull can replay a forced fallback frame and retrieve its stored particles.
- Push output description cannot invent a forced-frame image.
- Small feedback Viewer uses a single full-canvas evaluation and renders the next frame from history.
- Existing tests for explicit fallback raster and point/particle channel preservation remain in place.

Rust/Cargo tools are absent in the authoring environment; none of these tests or Windows builds was executed here. Static file/delta integrity checks do not imply a successful build. No CLI-specific source files were modified; `craft-compositor-cli` remains a separate package and executable.

## Consumer integration

Apply this delta over CORE-R64 in the **Craft Compositor** repository, verify/build and publish to `main` yourself, then update ComposeCraft's Git dependency using Cargo. Apply `cc-R138` only in the separate **ComposeCraft** repository. There is no required change to the saved graph format, core API versions, or the independent CLI command-line protocol.
