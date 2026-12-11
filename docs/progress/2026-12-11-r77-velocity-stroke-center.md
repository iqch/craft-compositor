# CORE-R77 — configurable velocity stroke center

- Restore `streak_center` as an active 0–1 fraction of the complete velocity stroke. `particle.position` is exactly at that fraction; total length remains `velocity × velocity_scale`.
- `streak_falloff=0` linearly reduces opacity from the particle (peak 1) to the two ends (0) independently; `1` disables the reduction. Edge fractions 0 and 1 work without division-by-zero.
- Retain pixel-distance antialiasing, rounded caps, ROI bins and deterministic parallel strips from R76.
- Preserve existing JSON names and values, including old center-position settings. `composecraft-runtime::SOURCE_REVISION` and root `REVISION` are both R77; deprecated composition-core marker remains frozen.
- Add tests for asymmetric segment placement, falloff, extremes and serial/parallel parity. Cargo/Windows tests have not been run in the authoring environment.
