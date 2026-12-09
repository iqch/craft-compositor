# Craft Compositor R61 — channel provenance, dirty, diagnostics

## Channel contract

- `dirty` is a list of names created, changed or deleted by the current node. It is not a revision timestamp.
- Cache and downstream invalidation continue to use internal `DirtyStamp` independently of `dirty`.
- `ChannelOrigin`: creator NodeId, frame, composition time (seconds) and wall-clock nanosecond timestamp.
- `ChannelModification`: last modifying NodeId, frame, composition time (seconds), wall-clock nanosecond timestamp.
- Pass-through must preserve creator/last-modified data, and Arc-backed raster pixels and other large allocations must remain shared. Pixel buffers are created only when an operation must change pixels.
- `DataFilter` marks removed channels as dirty. `DataMerge` keeps winning input provenance and resolves same-name/different-type channels explicitly.
- `PolyCurve` now passes all non-raster input channels through. If no input raster exists it emits curve/spline data without materializing a full-frame RGBA raster; with a raster it composites the curve.
- The executor records per-frame per-NodeId counts of actual evaluations, cache hits and accumulated inclusive nanoseconds when enabled. The ComposeCraft UI reads counters only under `COMPOSECRAFT_NODE_DIAGNOSTICS=ON`.

## Covered NodeOp types (49)

The central PacketExecutor supplies shared provenance/dirty handling to all node types; only specialized kernels require additional handling. The list is the scope of the API contract, not a claim that 49 individual render behaviors were independently regression-tested.

| Category | Node operations |
|---|---|
| Source/generator | Solid, Background, Checkerboard, Pattern, VectorField, Shape, Ramp, PolyCurve, CurveRegion, SdfMeta, Point, AnimCurve, Read, ImageInput, ExternalSource, ContainerInput |
| Processing/pass-through | Displace, Fit, Crop, Pan, ParticleEmit, ParticleSimulate, DataFilter, DataMerge, ParticleRender, CurveSelect, Exposure, Invert, Grade, ColorCorrect, Merge, Over, ChannelMath, RasterMix, ChannelShuffle, AlphaMult, Flip, FourPoints, Symmetry, Line, Ofx |
| Service/routing | Push, Pull, Viewer, Output, Write, Placeholder, Container, ContainerOutput |

## Testing

Unit tests cover dirty list contents, zero-copy raster identity, creator provenance, DataMerge/DataFilter propagation, PolyCurve without input raster, legacy Writer JSON defaults and execution/cache-hit instrumentation. Rust/Cargo execution was unavailable in the authoring environment; test results must be verified on the consuming Windows workspace.
