# Craft Compositor R35 — Line width-opacity spline and endpoint caps

## Model
- `NodeOp::Line` has a new `cap: StrokeCap` field with a Serde default of `Butt` for backwards-compatible JSON graphs.
- Existing `before`, `between`, and `after` segment toggles remain unchanged.

## Renderer
- `Butt`, `Round`, `Square` use the existing `StrokeCap` enum shared with PolyCurve.
- Enabled adjacent Line portions form a continuous interval; no cap is drawn at an internal join.
- Open ends of any selected range (segment or ray) use the chosen cap with pixel antialiasing.
- Width-opacity values are evaluated with the underlying `Profile::at()` interpolation, matching the graphical spline control in ComposeCraft.
- Named Point overrides, Raster input/output, ROI policy, and blend operation remain untouched.

## Validation
- Added tests for cap geometry (including joined segments), spline evaluation parity, and compatibility of old JSON missing `cap`.
- Static source review and ZIP verification only; Cargo/rustc unavailable in this environment.
