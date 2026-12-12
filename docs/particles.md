# CORE-R79 — Particle Modify and mass

`particle_modify` is a shared, serialized graph operation with two inputs (particles, sample raster). Its output retains all first-input channels, transforms and raster references. It does not forward the second input or modify its pixels. Controls: `activate`, `attribute`, `channel`, `scale`, `operation`. The default is active, Velocity, RGBA, 1.0, Add. Disabling Activate bypasses sampling entirely. A missing particle channel is an error when active; an empty system passes through.

Samples use nearest-pixel (floor of pixel-space coordinates), straight linear RGBA. RGBA supplies R/G for vectors, RGBA for colors, R for scalars; Red, Green, Blue, Alpha and linear Luminance broadcast. The selected value is multiplied by Scale before Add/Subtract/Multiply/Divide/Replace. A single sample is taken at the original particle position. The particle system matrix and packet particle transform are composed, then transformed by the inverse sample-raster channel matrix. Outside the raster, divide by zero, and non-finite arithmetic leave affected values unchanged. Mass and lifetime remain strictly positive (nonpositive results are rejected for that attribute); size clamps to zero. Color is not clamped, preserving HDR values. A singular raster transform is an explicit error.

Particles have positive `mass`, initially 1.0. Simulation integrates direct particle acceleration plus the existing global `acceleration` parameter divided by mass. The latter is now interpreted as force; the serialized parameter name stays unchanged for old graphs. Unit mass preserves previous results. This is a source-level API addition: any external Rust code constructing Particle literals must supply mass. Particle state is runtime-only, so old graph JSON does not require a mass field or migration.

Sampling requests the entire native raster, independent of output stripe. Uses existing Rayon workers for >=512 particles. Pure particle output shares the frame-level cache; mixed packets with a carried raster remain ROI-dependent. No additional filtering or expression engine. Tests added for all attributes and arithmetic, inverse transform, bypass, invalid values, mass integration, graph round-trip, registry and ROI independence. Rust compilation/test execution and Windows GUI smoke test are pending.

---

> **CORE-R77 current note:** Velocity strokes use `streak_center` (0–1) to place the particle at a chosen position along the full velocity-based stroke: 0 at the tail, 0.5 midway, 1 at the head. The particle is always the opacity peak. With `streak_falloff=0`, alpha fades linearly from the particle to either end *on each side's own length*; `streak_falloff=1` is uniform. Endpoint peaks are supported. Stroke length is speed × `velocity_scale`; width is particle `size` × `size_scale`, with pixel-distance coverage antialiasing, rounded caps, deterministic premultiplied-over and scanline-limited rendering on parallel strips. Old saved `streak_center` values are used again, without schema migration; old falloff values above 1 still normalize to 1 on deserialize.

> **R70 current note:** the particle system uses typed packets and immutable `Arc` storage. R60 caches full-frame temporal packets across ROI requests (including `Push.max_frames=1`) and restores independent raster-stripe parallelism. See [packet channels](packet-channels.md), [diagnostics](node-diagnostics.md) and [R60 progress](progress/2026-12-09-r60-temporal-render-performance.md). Earlier sections below are historical implementation notes.

# CORE-R45 — ParticleSystem packet contract and CPU particle nodes

The shared Craft-Compositor core owns the particle data type and its evaluation. ComposeCraft is the editor; AniCraft is a possible host supplying live point/curve/raster inputs. There is no release pin to either host; consumers resolve the current `craft-compositor` GitHub `main` through Cargo and refresh their lockfiles deliberately.

## Typed data

`composition_node_api::Channel::Particles(Arc<ParticleSystem>)` is the named `particles` packet channel. `ParticleSystem` has a name, a row-major homogeneous 3×3 transform matrix and an ordered vector of `Particle` records. Each particle has an ID, name, local-space position/velocity/acceleration (two components each), size, age, birth frame, lifetime and straight linear RGBA. Positions and speeds are in pixels and pixels/frame. Age, birth and lifetime are measured in **frames**, not seconds. Render converts color to premultiplied linear RGBA.

The system transform is applied by Particle Render, not by Particle Simulate. Particle positions produced by an emitter are local to the system; its matrix can move the whole set without changing individual positions. Duplicate IDs, non-finite values and particle counts over one million are rejected. Packet memory accounting includes particle records and names. Other packet channels can coexist with `particles`, and Pull/Push cache the same packet without resampling its particle data.

## Particle Emit

One particle output and two **generic** packet inputs: **Particle system / source** and the optional **Geometry source**. There is no special Previous particles socket. The primary input can receive a whole packet from Pull, from ExternalSource, or any other upstream node. If a `particles` channel exists, the emitter **appends** new records, preserving existing IDs, age, name and the system matrix. If no system exists, the emitter creates one with the specified `system_name` (or node name when empty) and initial transform. The emitter can also read geometry from this same packet. When the primary input comes from Pull and contains particles but no current geometry, an independent Point/Curve/Raster source can be connected to the second optional input. This is an emitter concern, not a special Push/Pull mode. Emission is capped at one million particles.

- `Point`: select `source_name` (`points.Hand` and short names are accepted) or the first Point channel. Missing input defaults to origin `[0,0]`. Direction and spread are in radians.
- `Curve`: select a named `PolyData` or an authored `native.curves` record, or all curves with an empty selector. Sample approximately by arc length of the control polygon / 128-segment native evaluation; emit along the curve normal rotated by the direction offset, with optional spread.
- `Raster`: sample a bounded up-to-256×256 region from the source image, weighted by alpha or linear premultiplied luminance. With zero density, no particles are emitted.

The node emits at most `rate` particles for **each evaluated frame**. Frame, node ID, seed and particle index determine randomness. Re-evaluating the same frame from the same **preceding-frame** snapshot produces the same result; the caller must not feed an already-updated snapshot from that same frame back into the emitter. It does not mutate a global simulation state. Large batches are generated on Rayon workers with index-stable ordering. Curve and raster sampling use cumulative distributions and logarithmic lookups instead of rescanning the entire source for every particle.

## Particle Simulate

One particle-packet input/output. Uses semi-implicit Euler: at each of `substeps`, `velocity += (particle.acceleration + node.acceleration) * (time_step/substeps)`, followed by `position += velocity * (time_step/substeps)`. Then `age += time_step`; remove particles with `age >= lifetime`. Default `time_step=1` frame and `substeps=1`. Other metadata in the incoming packet is retained. When a previous frame has not been cached, Pull evaluates the missing producer frames chronologically. A frame before the project start uses the generic fallback without inventing a particles channel. The emitter creates the system; the simulator can also treat a missing particles channel as an empty input if invoked independently. Large particle sets are advanced in parallel across the shared Rayon worker pool; each particle is updated independently, then expired/invalid records are removed.

## Particle Render

One required particle input and one optional background-raster input, with one raster output; its packet also retains the `particles` channel. Rendering is CPU ROI-aware, using the `ParticleSystem` transform. Modes: pixel points, antialiased circles scaled by particle size, and line strokes from the velocity. `size_scale` and `velocity_scale` are separate parameters. Raster output uses premultiplied linear RGBA and includes only the current tile. When a raster is provided, particles composite with it using Over (default), On Top, Behind, Plus, Multiply, Screen or Difference. Without a raster, the background is transparent. Raster dimensions inherit from the optional background input where available, otherwise from the project canvas. Projected primitives are assigned to non-overlapping 64-row stripes, rendered concurrently using a shared thread pool. Each stripe processes particles in original order, so overlapping alpha colors are deterministic and pixels are never shared between workers. Small workloads use a sequential fast path.

## Feedback and temporal evaluation

For cumulative effects: `Pull(name=History,offset=1) → Particle Emit (Particle system / source) → Particle Simulate → Push(name=History) → Particle Render → Viewer/Write`. To emit from the live host geometry, also connect `ExternalSource` or the raster/curve/point producer to the emitter's **optional Geometry source** input. For stateless emission, connect the geometry producer directly to the primary input or leave both inputs empty for a point at the origin. Push and Pull are generic typed packet cache/transport nodes; **neither creates, modifies, simulates nor removes particles**. Pull first reads cached previous frames. If the required frame is missing, it replays the upstream Push frames **chronologically** from the project start (or from the nearest available cached frame), so jumping straight to a later Timeline frame still provides the full packet. For zero-offset feedback, an uncached frame remains a safe fallback to prevent same-frame loops. Cache entries are volatile and limited by Push settings and the global memory budget. Without a history connection, a frame's emission is stateless and its simulation covers only that frame's newly born particles.

## Compatibility and verification

No existing graph node or packet channel is reinterpreted. The new operation kinds are `particle_emit`, `particle_simulate`, `particle_render`. Rendering remains internal to the shared `composition-node-basic` crate. This R45 source candidate includes type, graph/serialization, arithmetic, feedback, deterministic concurrent rendering and Push/Pull regression tests. The core engine already schedules independent ROI stripes in parallel where supported; this revision additionally parallelizes particle kernels even when temporal Push/Pull graph branches run serially. Threads are reused from Rayon's global pool; no thread is created per frame. A successful `cargo test` or Windows application build has **not** been verified in the authoring environment.

## CORE-R49: birth colors and compositing

**Geometry:** for PolyData NURBS (including the local PolyCurve output) and native CurveFile records, emitter points are sampled on the evaluated spline path, subdivided to a bounded resolution and weighted by segment arc length. The local segment tangent defines the normal direction. For polygonal paths, the existing straight edges remain correct. Control-point colors are interpolated along the curve parameter to define the birth tint; this interpolation is an approximation of the color interpolation used by the full Colored NURBS rasterizer, not a promise of exact pixel-level color parity. Native control colors are converted from their encoded sRGB representation into linear values; the curve's native opacity affects the inherited alpha.

**Raster:** the selected pixel is sampled in straight-linear RGBA (unpremultiplied from the packet raster). Alpha density uses source alpha; luminance density uses linear luminance weighted by alpha. This avoids erroneously multiplying alpha into RGB twice. A raster emitter needs a nonzero sampling weight to generate particles.

**Color at birth:** `particle.color[i] = source_color[i] * emitter_color[i]` for all four RGBA components. An uncolored point source uses white as the source tint. This is **initialization only**: particle attributes (`color`, size, velocity, age, and the other fields) can be freely modified by subsequent simulation or field nodes. No automatic resampling of the source at later frames and no immutability rule are implied.

**Particle Render:** optional input 2 `Background raster (optional)`. When that port is connected, its raster takes precedence. Otherwise a raster channel already in the particle input packet is used if present, or transparency if neither contains a raster. The `operation` parameter uses the shared `MergeOperation` enum; old JSON without the field defaults to `over`, and old one-socket nodes are upgraded to two sockets at graph load. With a raster, dimensions and metadata are inherited through the ordinary raster-size path; ROI compositing operates in premultiplied linear RGBA. The output still carries the editable particle system.

Tests cover geometry vs. control polygon, sampled RGBA multiplication, the alpha channel, compositing and the older JSON schema. Local Windows check, test and visual validation are required before publishing CORE-R49 to `main`.

## CORE-R51 — Geometry-only ROI correctness

Particle Emit and Particle Simulate may probe an upstream package using a tiny
1×1 raster request to obtain prior particle state or geometry. That sampled
raster and its raster-info/dirty metadata are not full-frame output and must
**not** pass through the geometry-only particle stages. All typed geometry and
particle attributes remain available; renderer pixels are computed over the
actual requested ROI. To composite particles over a background, connect the
optional Background raster input of Particle Render. Push/Pull fallback behavior
is unchanged. This eliminates the `node 14 returned a raster which does not
cover its requested ROI` Viewer failure seen with Pull→Emit→Simulate→Merge
Transient→Particle Render.

## CORE-R65: empty first-frame output and real history

At the configured forced fallback frame, Push without a connected Fallback output is intentionally data-empty even if its primary input contains new particles. This does not lose the simulation state: the real primary particle packet is still stored in temporal history for the next Pull. A cold seek that reconstructs the past reads this saved history after replay. No temporary raster, placeholder particle system or 1920×1080 image is fabricated by Push/Pull. Particle Render can still create a raster from real particle data using its own explicitly configured output dimensions. Full-canvas feedback previews at up to 4,194,304 pixels are evaluated as one region to prevent repeated Push/Pull computation per small ROI band.

## CORE-R67–R70: particle-data cache versus raster bands

The current performance contract separates **frame-global particle state** from **tile-local raster output**. For Particle Render, a stable small ROI is used to request frame-global particle data. When an upstream raster is actually needed, a separate request for the real output ROI preserves that background's pixels and dimensions. A connected dedicated background socket remains preferred. Particle Emit and Particle Simulate may share a frame-global cached packet across bands **only when** the output contains no `Raster` or `RasterInfo`. With either raster channel present, data remains per-ROI to avoid reusing wrong pixels. Local dirty notifications on particle nodes invalidate the shared frame-global entry.

Consequently, a Writer can evaluate Particle Render once per band while evaluating particle-only Emit/Simulate approximately once per frame. These counts reflect different tasks; see [node diagnostics](node-diagnostics.md). CORE-R68 corrected a test fixture canvas used for ROI raster parity; it did not change the engine algorithm. See [R67 source note](progress/2026-12-10-r67-particle-frame-data-cache.md).
