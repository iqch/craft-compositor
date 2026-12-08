# CORE-R48 — Restore particle packet API and generic Pull fallback

## Failure observed

Windows `cargo check --workspace --all-targets --jobs 8`, 2026-12-08 20:16, failed in `composition-node-basic` with unresolved `composition_node_api::{Particle, ParticleSystem, PARTICLES_CHANNEL}`, missing `Channel::Particles` and `ChannelContract::Particles`, and missing `Packet::particles`/`set_particles` methods. The `E0034` `.cloned()` ambiguity is a downstream symptom of the unresolved particle accessor.

The complete API implementation already existed in the CORE-R44 authored delta, but `crates/composition-node-api/src/lib.rs` was not redistributed in the later CORE-R45, R46, or R47 deltas. The logged local build therefore used an API incompatible with the newer particle node code. The exact local file hash is not in the log, so the reason for its absence (missed patch, overwrite, or merging) is not established.

## R48 patch contents

- Re-ship `crates/composition-node-api/src/lib.rs` from CORE-R44, including `Particle`, `ParticleSystem`, `Channel::Particles`, `ChannelContract::Particles`, `PARTICLES_CHANNEL`, `Packet::particles`, `Packet::set_particles`, packet cloning/inheritance, validation, byte accounting, and particle API tests.
- Remove the synthetic empty particle system created by `PacketExecutor::temporal_blank`. The generic transparent fallback is still returned as a raster packet **without** particles. When an actual Fallback input is wired, Push/Pull continue to return that input unchanged; `fallback_frame` behavior is not altered.
- Add a targeted regression test that missing history has no `particles` channel and a transparent raster.
- Synchronize `REVISION` and `composecraft-runtime::SOURCE_REVISION` to `CRAFT-COMPOSITOR-CORE-R48` and update README.

## Compatibility and limitations

No changes to `Particle Emit`, `Particle Simulate`, `Particle Render`, graph schema, Rayon, frame/time, or particle renderer. Push/Pull remain generic packet transport and cache. `fallback_frame = 1` remains valid for explicit initial conditions and is not removed from the user's graph.

This is a **root-relative ZIP delta** over CORE-R47, not a complete source snapshot. Apply over the existing checkout. Static symbol, contract and ZIP checks were performed; Cargo/rustc are unavailable in the authoring environment, so Rust compilation and runtime tests have **not** been executed.

Windows validation:

```cmd
cargo check --workspace --all-targets --jobs 8
cargo test --workspace --all-targets --jobs 8
```

Do not publish the shared core or refresh ComposeCraft's Git dependency until these checks pass. The existing local build script `scripts\build\build.cmd check` may be used instead of direct Cargo commands.
