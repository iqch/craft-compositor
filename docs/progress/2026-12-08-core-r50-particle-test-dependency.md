# CORE-R50 — particle test dependency and revision synchronization

- Declare `serde_json.workspace = true` under `composition-node-basic` `dev-dependencies`, fixing E0433 in the R49 Particle Render backward-compatibility test while keeping JSON off the crate's production dependency surface.
- Synchronize `composecraft-runtime::SOURCE_REVISION` with the root `REVISION` to prevent revision-consistency tests from failing.
- No changes to the particle emitter, renderer, simulation, channels, Push/Pull, or data format.
- Validation pending: `cargo check --workspace --all-targets --jobs 8` and `cargo test --workspace --all-targets --jobs 8`.
