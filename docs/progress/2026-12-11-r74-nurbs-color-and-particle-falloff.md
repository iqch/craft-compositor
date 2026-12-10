# CORE-R74 — Particle Render falloff and native NURBS birth color

Status: source delta; Windows compile/tests not yet confirmed.

## Native NURBS color ownership

For PolyCurve NURBS and `NativeCurves`, Particle Emit uses `craft_nurbs::NurbsPath::evaluate_color(u, hsv)` with the exact parameter of the born particle. It does not interpolate colors across control indices, approximate them with custom color-spline positions, or infer a color from an inserted vertex index. The source `NurbsPath` determines both geometry and color. The returned display-sRGB components are converted to the compositor's linear RGB packet representation; alpha remains straight and is multiplied by native-object opacity and the emitter's birth tint. Polygon-mode curves use their explicit straight-linear endpoint colors.

For native PolyCurve knot insertion, `PolyData::insert_at` now obtains all refined control colors directly from `NurbsPath::insert_vertex`, which already handles weighted color interpolation in `craft-nurbs`. This removes a second custom color-refinement route in ComposeCraft. Tests verify colors before/after knot insertion at 81 parameter positions and compare sampled emitted colors.

The API is present in the pinned craft-nurbs source commit `9b6a12d1d05183bf3e414a7fd3fa5e785c9e7ca3`, so no craft-nurbs change is required.

## New controls

Particle Render now stores `circle_falloff` in `[0,1]`, `streak_falloff` in `[0,16]` and `streak_center` in `[0,1]` (default `0.75`) with compatible serde defaults. `circle_falloff=1` means linear decay from circle center to radius; `0` retains the previous flat disc. Velocity strokes have a peak at the specified fractional position from tail to current particle point; the degree of fade toward both ends follows the nonnegative falloff exponent, with `0` disabling the fade.

The independent ComposeCraft GUI exposes these parameters in Particle Render properties only in their relevant modes. CORE code validates value ranges. Tests cover alpha differences between center/edge and peak/endpoints, serial vs parallel rendering and JSON compatibility.

## Validation

Static source and package checks are possible in this environment. Cargo/Rust and Windows GUI execution have not been run. Validate with the normal CORE workspace tests and release build before publishing, followed by ComposeCraft release build and manual examination of a gradient NURBS before and after inserting a vertex.
