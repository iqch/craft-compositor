# Craft Compositor CORE-R38 — Restore SOURCE_REVISION publishing contract

The R37 change replaced `composecraft_runtime::SOURCE_REVISION`'s literal declaration with a reference to `composition_core::SOURCE_REVISION`. The existing local publishing script reads the source constant to determine the commit revision **before invoking Cargo**, and rejects a non-literal expression with `Cannot determine SOURCE_REVISION for the commit.`

R38 restores a literal `pub const SOURCE_REVISION: &str = "CRAFT-COMPOSITOR-CORE-R38";` in `crates/composecraft-runtime/src/lib.rs`, and advances the root `REVISION` file to the same value. A new test asserts that the runtime and core revision strings match (the core embeds `REVISION` via `include_str!`).

No runtime rendering behavior, node implementations, or public type signatures are changed. The publisher script itself is local and excluded from version control, so it is not modified.

Validation: source diff and ZIP integrity checked. The originating Windows build log stops before Cargo. No Rust compilation or tests were run here.

Run the usual release pipeline after overlaying this patch on CORE-R37. If it still fails at revision detection, inspect the local script's source parser because that script was not included in the provided sources.
