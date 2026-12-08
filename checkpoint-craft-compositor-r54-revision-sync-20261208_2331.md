# Craft Compositor CORE-R54 — revision synchronization

Date: 2026-12-08 23:31:46 +0200 (Europe/Chisinau)

## Base
Apply CORE-R54 over CORE-R53. CORE-R53 already fixed particle canvas resolution; CORE-R54 does not change renderer logic.

## Root cause
Build log `craft-compositor-build-20261208_233000-release-26108.log` shows that `cargo check --workspace --all-targets` passed and 47/48 composecraft-runtime tests passed. `runtime_and_core_revision_match` fails because `composecraft-runtime::SOURCE_REVISION` was R52 while `composition-core::SOURCE_REVISION` reads R53 from the root `REVISION`.

## Delta
- `REVISION`: CRAFT-COMPOSITOR-CORE-R54
- `crates/composecraft-runtime/src/lib.rs`: SOURCE_REVISION synchronized to CORE-R54

## Verification
- Verified the revision declaration occurs once in the source.
- Verified that the runtime test compares `SOURCE_REVISION` with `composition_core::SOURCE_REVISION.trim()`.
- Rust compilation/tests were not run in this environment; rerun the full publishing pipeline on Windows.

## Important
Root `REVISION` and runtime `SOURCE_REVISION` must be updated together for every subsequent CORE revision.
