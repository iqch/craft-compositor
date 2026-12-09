# Craft Compositor CORE-R67 — particle frame data and ROI rendering

Date: 2026-12-10 (Europe/Chisinau). Base: CORE-R66.

## Defect

A Writer renders a 1920×1080 frame as multiple raster ROI bands. Particle Render requested its entire upstream packet separately for every band. In a graph using Pull → Particle Emit → Particle Simulate → Push/Transient Merge → Particle Render, the simulation was recomputed for each band even when particles did not change. A typical report contained one Pull/Push execution but about 136 Emit/Simulate executions and 136 raster renders. The latter are expected for individual bands; the former are redundant.

## Implementation

- Particle Render first requests frame-global particle data using a stable 1×1 ROI. When a raster needs to be composited from its first input, it requests that first input again at the actual tile ROI; the optional independent background input takes precedence. This preserves pixel correctness and data channels.
- Particle Emit and Particle Simulate cache a frame-global packet under a shared ROI-independent key only when the actual output contains neither Raster nor RasterInfo channels. If a raster flows through either node, its individual ROI continues to determine cache identity and evaluation.
- Dirty notifications on those particle processing nodes invalidate their whole-frame data cache, including when the edit was reported with a local ROI. Upstream dirty propagation retains the existing downstream invalidation behavior.
- Packet payloads remain Arc-backed and the normal raster renderer still evaluates independent bands in parallel. No graph format, node API, dependencies or CLI flags have changed.

## Regression checks added

1. Seventeen concurrent raster band requests through Push / Transient / Emit / Simulate share one calculated particle state while Particle Render executes once per band.
2. A raster carried through Emit/Simulate remains valid at separate source ROIs.
3. An independent background still renders by band without recomputing particle state.
4. Marking a local ROI dirty on a data-only Particle Emit invalidates its frame-global cache.

## Verification status

Source structure and delimiter balance verified, ZIP CRC verified. No Rust/Cargo executable is available in the authoring environment; no claims of successful compilation, automated test runs, or Windows execution are made. Build and test CORE-R67 before publishing it to main. Only then update consumer lockfiles.
