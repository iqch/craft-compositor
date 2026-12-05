# R24 — native CurveFile / PolyCurve render parity candidate

Base: supplied `craft-compositor.R23.zip`. No public API or JSON changes. Cargo.toml and Cargo.lock are unchanged. R23 lock records craft-nurbs SHA `9b6a12d1d05183bf3e414a7fd3fa5e785c9e7ca3`; the APIs used here were checked against the supplied CN.010 snapshot, not a checkout of that SHA. Verify that the actual dependency contains CN.010 base-only DebrisFrames and the CN.011 periodic-knot fix described by the render-parity checkpoint. No commit/push.

- Materialized Debris is visible independently of authored source visibility. Its path coordinates are in the base-local frame, so use the base affine, not the source affine. Preserve source paint, opacity, weights, knots and authored data. Deferred projection uses the relative affine, reference frame, and inverse bind map; stored anchors are retained. Reject mismatched anchor count, singular deferred frames or zero deferred scale instead of guessing.
- Mute skips painting, not dependency geometry. Outline uses a black one-unit plain stroke, with no fill or colored stroke, so fill-only sources have a visible contour. Authored visible records keep their own visibility. Exact phase keys do not evaluate an unnecessary neighbor; existing pixel-space phase blending and nearest-phase geometry policy are unchanged.
- For paths with enabled closed pastes, use even-odd fill coverage through Craft NURBS' existing raster API. Stroke keeps the previous winding rules. Both native bundles and editable PolyCurve fill use this policy. Independent CurveRecords are still composited individually, not treated as one compound hole path. Direct PreparedCurve consumers outside this library still need the equivalent fix in Craft NURBS or their adapter.
- Native rendering prepares once per requested ROI and rasterizes bounded 512-pixel tiles in global coordinates. Errors carry curve / binding / source / phase IDs. File-level errors still propagate; no silent partial-image recovery or automatic anchor-signature regeneration.

## Validation

Added pixel-level tests: hidden source and base affine; opacity, Outline and Mute; deferred reference/map; muted nested dependency; hole/island and disabled paste in both render paths; ROI band/tile consistency. Rust toolchain unavailable in the preparation environment. These are unexecuted regression tests, not a passing test report. Original failing valid JSON is not available (the earlier example is truncated). After extracting, run:

```sh
cargo check -p composition-node-basic --all-targets --locked
cargo test -p composition-node-basic --locked -- --test-threads=1
```

If dependency changes are required, update the lock against the verified published Craft NURBS revision before repeating the tests. Compare actual VC/AC/CC sample at equal transforms after rebinding and rebuilding consumers. Check periodic smooth guides, nested paste seam and phase interpolation separately on real sample data.
