# CORE-R46 — Particle registry compilation fix

The CORE-R45 candidate ZIP accidentally omitted `crates/composition-node-registry/src/lib.rs`, although the working tree already mapped the three new `NodeOp` variants to `BasicKernel`. The omission caused E0004 during `cargo check --workspace --all-targets`.

This delta includes the registry with all three `particle_*` kinds registered and matched exhaustively, plus a regression test that checks dispatch. It also aligns the runtime's literal `SOURCE_REVISION` with the root `REVISION` file to prevent the existing runtime/core revision consistency test from failing (`R43` vs `R45`). No particle evaluation algorithms, packet formats, Push/Pull behavior, Cargo dependencies or Cargo.lock changed.

Apply on top of CORE-R45. Validate with `cargo check --workspace --all-targets --jobs 8` then `cargo test --workspace --all-targets --jobs 8`. These commands have **not** been run in the authoring environment; this is a source fix, not a verified release.

The local build wrapper writes `CORE-R14 pipeline` into its first log line independently of the source revision. It is not proof of the compiled library revision; the wrapper under `scripts/` is not included in this snapshot/delta.
