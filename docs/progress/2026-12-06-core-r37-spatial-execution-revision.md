# Craft Compositor CORE-R37 — spatial execution and revision reporting

- Added root `REVISION` file, embedded as a public constant `composition_core::SOURCE_REVISION` and forwarded through `composecraft_runtime::SOURCE_REVISION`. Values are stored in compiled library sources, not inferred from host progress documents.
- Added end-to-end, non-GUI regression tests in composition-engine for Background → Line, Background → 4Points and Background → Symmetry, exercising the pull packet executor (rather than calling individual kernel helper functions).
- Tests assert actual raster pixels. Line must render opaque white over opaque red; 4Points identity preserves the image; Symmetry mirror preserves an opaque uniform image.
- Graph schema, renderer kernels, and existing operations are unchanged. These tests are necessary for locating the still-unverified runtime cause of a missing Line. They do not establish that the reported display defect is fixed without running them.
- Verify: `cargo check --workspace --all-targets --jobs 8`, `cargo test --workspace --jobs 8`.
- Compilation and tests were not run in the patch-authoring environment (Rust toolchain unavailable).
