# R25 — PolyCurve CurveFile coordinate contract

Base: supplied R23 + supplied R24 delta (20261205_1857). Patch label R25; runtime source revision string already reads CORE-R25 in the supplied base. Cargo manifests and lock unchanged.

## Diagnosis

`parse_polycurve_bundle_json` retains root `xf` in the CurveFile but intentionally exposes local-space editable PolyData. `curve_stack::file_image` passes the edited local path and the retained `xf` to `PreparedCurve`, which already applies `xf` to the outline; applying the transform to the stored proxy as well would double-transform rendering and invalidate Debris frame coordinates. The actual confirmed mismatch is both packet outputs of PolyCurve: they previously published the local proxy as a canvas-space `curve` channel. Input mode also kept a stale `primary_file`, so a connected canvas-space curve could be rendered with an unrelated saved matrix.

## Change

`composition_core::polycurve_canvas_proxy(&local, file.as_ref(), stroke)` builds a temporary world-space projection using `NurbsPath::transformed(root.xf)` (CN.010 API), retains weights/corners/knots/pasted topology through the native path, and updates proxy vertices. No affine is baked into the stored JSON or authored bundle. Identity/no-file paths keep prior behavior. The existing 512-control proxy limitation is unchanged; the full authored bundle is still used for direct rasterization. Both primary geometry outputs use this projection, and the evaluated Input node clears only its transient saved primary file, not the graph. Native bundle input retains precedence. Extra block rasterization already uses each block's own bundle/xf; the existing single-curve channel still represents the primary block only.

## Host integration

The host must store both values returned by `parse_polycurve_bundle_json`. The first is the local editable proxy, the second the complete native file. For canvas overlays, use the new projection helper rather than plotting the local `vertices` directly. For control editing, map canvas points through the inverse root affine before writing local vertices; reject non-invertible transforms. Never save a projected proxy into `primary_file` or `encode_polycurve_bundle_json` as though it were local. A host that discarded the second value cannot recover its original transform from the first. The host UI source was not supplied and is not modified by this delta.

## Validation

Added executor regression `imported_polycurve_affine_matches_raster_geometry_and_input`: rotation, anisotropic scale, translation, exact native evaluation, import/export equality, both geometry outputs, Input with retained old bundle, and off-origin ROI alpha. Existing R24 tests remain intact. Static review only: Rust toolchain is unavailable in the current environment. Cargo.lock pins craft-nurbs main at 9b6a12d1d05183bf3e414a7fd3fa5e785c9e7ca3; local API reviewed against cn.010.zip, equivalence of the pinned git revision has not been verified. No real valid user CurveFile or host GUI verification for this symptom. Run `cargo check --workspace --all-targets --locked` and `cargo test -p composition-engine imported_polycurve_affine_matches_raster_geometry_and_input --locked -- --test-threads=1` before acceptance.
