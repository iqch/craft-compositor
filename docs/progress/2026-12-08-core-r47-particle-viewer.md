# CORE-R47 — Particle execution and Viewer regression

## Observed failure

`pfx.json`, node 9 Particle Emit, reports `node 9 is not handled by BasicKernel` in editor Diagnostics although `NodeRegistry` advertises particle support. The published `composition-node-basic/src/lib.rs` lacks `mod particles`, the particle output descriptions and the execution dispatch. The implementation exists separately in `src/particles.rs` but was not wired in the published library source. CORE-R46 checked registry lookup, not actual packet evaluation.

The separate Viewer status `node 15 has no inherited raster size` comes from `composecraft-runtime/src/io_pipeline.rs::node_output_size`: `ParticleRender` produces its own raster but was missing from the output-size match.

## Changes

- Reinstate the particle BasicKernel dispatch and output descriptions from the prepared R44 implementation. The logic in `particles.rs` is unchanged.
- Treat the `ParticleRender` output as a raster of the project canvas size, regardless of the geometry-only input.
- Add an end-to-end runtime test using PolyCurve's curve port (output 1) to emit 16 particles at frame 1 and render visible pixels through Viewer.
- Strengthen the registry test: execute a real ParticleEmit kernel and assert 16 particle records; mere `registry.get()` is insufficient.
- Update root and runtime revision stamps to CRAFT-COMPOSITOR-CORE-R47.

## User graph considerations

- PolyCurve output 1 is the dedicated curve data port. Output 0 is a raster plus auxiliary curve channel, so it may also work but performs unnecessary raster evaluation.
- In pfx.json, Push `fallback_frame: 1` makes Push return fallback, not the simulated particle packet, on frame 1. Set to `null` to preserve frame 1 while Pull offset=1 returns its fallback for missing frame 0.
- Push/Pull remain generic packet caches; emission and simulation logic is unchanged.
- The existing `Merge Transient` passes A and forces B evaluation: it is not the missing particle-channel cause.

## Validation

Static source inspection and ZIP integrity are confirmed. Tests have been authored but **not executed** because cargo/rustc is unavailable in the authoring environment. Apply on top of CORE-R46, run `cargo test --workspace --all-targets`, update GitHub `main`, then update ComposeCraft Cargo.lock and rebuild the app.
