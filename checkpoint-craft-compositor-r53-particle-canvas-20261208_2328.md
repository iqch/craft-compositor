# Craft Compositor CORE-R53 — particle canvas regression

- Source: CORE-R52.
- Reported build: cargo check passed, cargo test failed 2/46 runtime tests.
- Fix: Particle Render with Apply to input enabled inherits connected raster size or project canvas for particles-only streams; only transparent render mode uses explicit fallback dimensions.
- Tests added: particles-only project dimensions, connected background dimensions and explicit transparent fallback dimensions.
- Source compilation/tests cannot be run in this environment (cargo unavailable).
- Apply root-relative delta to craft-compositor, then run cargo check --workspace --all-targets and cargo test --workspace.
