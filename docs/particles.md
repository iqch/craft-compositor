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

One particle-packet input/output. Uses semi-implicit Euler: at each of `substeps`, `velocity += (particle.acceleration + node.acceleration) * (time_step/substeps)`, followed by `position += velocity * (time_step/substeps)`. Then `age += time_step`; remove particles with `age >= lifetime`. Default `time_step=1` frame and `substeps=1`. Other metadata in the incoming packet is retained. If Pull has not yet cached a previous frame, it returns its generic transparent raster fallback without a particles channel. The emitter creates the system; the simulator can also treat a missing particles channel as an empty input if invoked independently. Large particle sets are advanced in parallel across the shared Rayon worker pool; each particle is updated independently, then expired/invalid records are removed.

## Particle Render

One particle input, one raster output; its packet also retains the `particles` channel. Rendering is CPU ROI-aware, using the `ParticleSystem` transform. Modes: pixel points, antialiased circles scaled by particle size, and line strokes from the velocity. `size_scale` and `velocity_scale` are separate parameters. Raster output uses premultiplied linear RGBA and includes only the current tile. Projected primitives are assigned to non-overlapping 64-row stripes, rendered concurrently using a shared thread pool. Each stripe processes particles in original order, so overlapping alpha colors are deterministic and pixels are never shared between workers. Small workloads use a sequential fast path.

## Feedback and temporal evaluation

For cumulative effects: `Pull(name=History,offset=1) → Particle Emit (Particle system / source) → Particle Simulate → Push(name=History) → Particle Render → Viewer/Write`. To emit from the live host geometry, also connect `ExternalSource` or the raster/curve/point producer to the emitter's **optional Geometry source** input. For stateless emission, connect the geometry producer directly to the primary input or leave both inputs empty for a point at the origin. Push and Pull are generic typed packet cache/transport nodes; **neither creates, modifies, simulates nor removes particles**. Pull returns only **already cached** previous frames; it does not replay earlier frames or run the upstream simulation automatically. Evaluate frames in ascending order to populate history. Cache entries are volatile and limited by Push settings and the global memory budget. Without a history connection, a frame's emission is stateless and its simulation covers only that frame's newly born particles.

## Compatibility and verification

No existing graph node or packet channel is reinterpreted. The new operation kinds are `particle_emit`, `particle_simulate`, `particle_render`. Rendering remains internal to the shared `composition-node-basic` crate. This R45 source candidate includes type, graph/serialization, arithmetic, feedback, deterministic concurrent rendering and Push/Pull regression tests. The core engine already schedules independent ROI stripes in parallel where supported; this revision additionally parallelizes particle kernels even when temporal Push/Pull graph branches run serially. Threads are reused from Rayon's global pool; no thread is created per frame. A successful `cargo test` or Windows application build has **not** been verified in the authoring environment.
