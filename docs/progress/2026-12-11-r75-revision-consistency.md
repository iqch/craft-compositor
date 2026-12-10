# CORE-R75 — Restore canonical revision label

Date: 2026-12-11. Scope: build metadata and documentation only.

## Root cause

CORE-R74 accidentally changed the root `REVISION` file to `CORE-R74`, while the published runtime constant and all previous R68–R73 root labels use the full `CRAFT-COMPOSITOR-CORE-RNN` format. The existing `composecraft-runtime::tests::runtime_and_core_revision_match` test intentionally requires byte-for-byte equality of those strings, so it failed during `cargo test --workspace`.

The user's Windows log `craft-compositor-build-20261211_003223-release-16768.log` shows `cargo check --workspace --all-targets` succeeding, then the runtime test failing with `left: "CRAFT-COMPOSITOR-CORE-R74"` and `right: "CORE-R74"`. No release build was attempted. The `InputResolver.requested` warning is unrelated.

## Change

- Root `REVISION` = `CRAFT-COMPOSITOR-CORE-R75`.
- Runtime `SOURCE_REVISION` = `CRAFT-COMPOSITOR-CORE-R75` (kept as a literal for publishing script compatibility).
- README and this note reflect the corrected revision and test status.

No runtime algorithms, API, graph schema, tests or Cargo dependencies were changed. The existing revision equality regression test protects the contract.

## Acceptance

1. Apply this delta over CORE-R74.
2. Run the existing workspace check/test/release build; confirm `runtime_and_core_revision_match` passes.
3. Record a new successful Windows build log before promoting R75 to consumers.

No Windows Cargo verification was performed while authoring this delta.
