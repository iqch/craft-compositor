# Craft Compositor R62 — PolyCurve raster/data contract

This patch addresses the five composition-engine tests failing in the user-provided R61 release build log (2026-12-09 17:55).

- PolyCurve without an upstream raster is a data-only node. It creates/updates `curve` and spline data while passing every other input channel unchanged. It must not invent a raster or raster info.
- PolyCurve with an upstream raster can composite the curve onto the provided raster. The raster can be passed as a shared Arc-backed channel until the compositing operation requires new pixels.
- The main PolyCurve output requests the actual upstream packet; it does not use the geometry-only shortcut that could discard named Point/particle/other channels.
- Descriptions of the primary output no longer advertise `raster` for raster-free PolyCurve, and Point only advertises an inherited raster if one exists.
- Existing rasterization regressions now explicitly provide a transparent Background input. A new engine regression verifies colored Point passthrough from a data-only source to PolyCurve, with no raster allocation and correct metadata.

Root revision and composecraft-runtime::SOURCE_REVISION both use CRAFT-COMPOSITOR-CORE-R62; the compatibility marker in composition-core remains unchanged, avoiding a revision-triggered rebuild cascade.

## Verification

The five R61 failures have been traced to a contract mismatch in tests and a data-loss defect in a geometry-only shortcut. Source-level assertions and ZIP content verification were performed; the Rust compiler is not available in the preparation environment. `cargo check`, `cargo test` and release build must still be executed in the target Windows environment. No claim is made that they passed.
