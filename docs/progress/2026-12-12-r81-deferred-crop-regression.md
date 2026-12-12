# CORE-R81 — deferred output Crop regression fixes

Base: CORE-R80. Windows build log: 2026-12-12 18:24:15, cargo check passed; composecraft-runtime 49 passed, 2 failed. No release build completed.

- Pan: preserve the raw raster and transform matrix, assert the translated pixel at X=1 in Viewer instead of X=0.
- Deferred rendering: derive explicit Crop bounds from the plan (half-open canvas coordinates), intersect nested crops, propagate through alpha-preserving unary color operations and zero-radius Blur, and remap finite transformed bounds conservatively. Writer output scales those bounds and preserves them while assigning its format. A nonzero Blur may expand the domain; no restrictive crop is advertised there. Legacy leaf and multi-input inferred crop propagation remains incomplete.
- Regression tests: explicit embedded crop [1,1,4,3] and nonempty pixels, tile-independent metadata and resized output, actual disk Writer PNG dimensions and content.
- Independent numerical checks passed; Cargo and Rust tests not run in the patch environment (toolchain unavailable). No Git publication performed.
