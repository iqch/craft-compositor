# PolyCurve — native NURBS, named packet geometry and profiles (CORE-R08)

## CORE-R16 — geometry-only output and fill metadata

See [curve fields](curve-fields.md) for the new output 1, fill attribute, Region and SDF Meta contracts. The existing output 0 remains mixed Raster + Curve.


## CORE-R10 — pixel-space sampling

Requires the CN.003 API on the published `craft-nurbs` main branch, not the previous v0.2.0 tag. The actual new commit was not supplied; Cargo resolves and records it in Cargo.lock. Do not publish this engine revision before the upstream library and the complete engine tests/build pass.

PolyCurve has three node parameters: `adaptive_sampling` (true), `max_segment_length_px` (2.0), `max_deviation_px` (0.25). Older JSON without these fields uses the defaults. Both numeric values must be finite and positive, including in legacy mode. The flat fields are available to existing presets/parameter evaluation. Disabled sampling explicitly retains the old 64-step colored path. The two numeric settings are used only by the adaptive colored stroke path; ordinary fill and plain strokes retain their tolerance of 0.025.

The engine calls `PreparedCurve::new_with_sampling` for colored strokes. Curve coordinates are already output pixels, so both preparation and all tile/scanline requests use the same identity global view; a downstream Pan still transforms the already-rendered raster or passes transformed curve coordinates to a downstream PolyCurve. Viewer zoom does not change the geometry. Sampling errors propagate rather than silently coarsening or falling back.

A bounded eight-entry immutable prepared-geometry LRU cache keys on the complete evaluated PolyData (including placement, topology, vertices and profiles), effective paints, width, join, cap and sampling. No ROI enters the key. Lookup/insert hold the mutex briefly; expensive preparation and rasterization run outside the lock. Concurrent misses may prepare duplicate geometry; only one matching result is retained. Changed animation values naturally change the key. RGBA8 coverage/color adapter, crop calculation and native geometry are unchanged. The CN.003 guarantee covers centerline arc length and deviation, not the outer edges of a wide stroke or every visual artifact.

## CORE-R09 — stroke caps

PolyCurve has a node-level `cap` (`butt`, `round`, `square`); old documents and new nodes default to Butt. Join remains independent. Both native plain/colored paths forward the cap to `craft_nurbs::StrokeStyle.cap`; the float Polygon path implements equivalent endpoint geometry. Closed paths ignore caps. Square uses conservative sqrt(2) radius padding for diagonal endpoints, with existing miter and colored offset/width bounds retained. Presets/graph commands serialize the field normally. No dependency update to CN.002 is needed for this feature.

## Sampling follow-up in Craft NURBS

CN.002 `crates/craft-nurbs/src/colored.rs`, `ColorStroke::strip`, clamps `steps` to 64..8192 and samples a uniform parameter grid with extra knot/paste boundaries. `PreparedCurve::new` passes steps through; the compositor currently supplies 64. Length-domain profiles do not change geometric sampling. The existing `Frames` arc-length table is private to the paste implementation and the public `length_range_to_parameters` maps ranges, not a configurable strip sampling policy. No maximum spatial segment length exists on this raster path. Request a library-level adaptive/arc-length sampler in transformed raster coordinates, preserving exact knots, corners, paste boundaries and original u values for color/profile evaluation. Bound maximum chord length (suggested 2–4 raster pixels) and deviation from the real curve, subdivide wide/offset strip edges as necessary, retain budgets with explicit errors, and test highly nonuniform weights, dense controls, periodic seams, caps, ROI invariance and large curves. A minimum step length alone does not prevent long segments; increasing global steps is not a guaranteed fix. CORE-R09 intentionally does not change sampling. Artifact cause is plausible from source and screenshot, not yet isolated with a reproducible curve.

CORE-R08 supersedes the uncompiled CORE-R07 candidate and is a cumulative delta over the verified CORE-R06 baseline. The original CN.002 source archive was inspected. The workspace pins `craft-nurbs` at `21a29737b1fd432074923d0f5a118a4329a90f82` (CN.002 / v0.2.0). Cargo resolves the real lockfile. No GUI dependency is present in the engine.

## Model and serialization

`PolyData` has `name`, `mode` (`polygon` or `nurbs`), `closed`, `vertices`, optional `native` and optional `colored`. New curves are NURBS; old coordinate-array JSON remains Polygon. Vertices have point, positive weight, corner and optional straight linear RGBA. Absent vertex color inherits the rendering node's stroke. The optional `native` is a serialized `craft_nurbs::NurbsPath` retaining the native knot vector after shape-preserving refinement. `native_path(stroke)` synchronizes editable controls with the native topology rather than regenerating uniform knots after every coordinate or weight edit. Changes to mode, closure or corner topology may rebuild the curve. Pasted subcurves imported through arbitrary native JSON are not supported by the compositor adapter; its bounds and transform contract is for the editable base curve.

`NodeOp::PolyCurve` adds `curve_source`, `fill_enabled`, `stroke_enabled`. The defaults are `local`, true, true. `input` consumes the first upstream packet's `curve` channel each evaluation and reports a missing channel rather than silently generating unrelated geometry. `edited_input` is a saved editable snapshot of that incoming curve, captured by the host. It uses local geometry from then on; upstream changes do not automatically rebase the edits. Raster dimensions, Crop, Apply and the node's appearance remain independent of the geometry source. Disable Use Crop when the newly edited geometry should extend beyond the incoming Crop. Both fill and stroke may be absent; a transparent raster and the structured channels are still emitted. The existing format cannot encode an explicitly empty Crop rectangle.

## Packet

Output socket 0 retains raster, raster info, curve and dirty channels. The curve name is a field of the curve, not a separate output or a channel key. With colored enabled, the same packet also contains `spline.width`, `spline.offset`, `spline.opacity`, each `Channel::Spline(Arc<SplineData>)` with a `Profile` and a `SplineDomain`. Width and offset domains are Parameter or Length; opacity is AcrossStroke, not the longitudinal color domain. Width range is [0,2], offset [-1,1], opacity [0,1]. Profile endpoints have x=0 and x=1, sorted internal points, at most 128 points. The native interpolation is shape-preserving cubic. The explicit colored option is authoritative; old R07 per-vertex colors remain stored but affect the stroke only after colored is enabled. A non-colored PolyCurve replaces its own curve and removes stale associated profile channels even with Apply enabled. Other packet channels survive Apply according to the existing contract.

Pan maps control positions by `origin + (point-origin)*2^(zoom-zoom_neutral) + move`. Stored exact knot topology is retained, color/weights/names remain unchanged, normalized spline profiles pass through. The absolute offset amount is scaled; an out-of-range resulting style is reported rather than silently clamped. Pan can forward a geometry-only packet without fabricating a raster. On subsequent PolyCurve rasterization the receiving node sets its own stroke width and fill/stroke appearance.

## Editing

`insertion_preview(point,threshold,stroke)` finds a nearby parameter on the actual native curve, not the control polygon. `insert_at` calls the library's `NurbsPath::insert_vertex` in a close NURBS region, preserves the resulting native path and replaces the control list with the refined controls. Cubic refinement adds a control; lower degrees can need additional controls because the library elevates degree before insertion. Shape is preserved in the native math, not necessarily the HSV interpolation or the pixel-identical tessellation of a colored strip. When farther away, the existing polygon edge / open-end insertion rule is used and topology is rebuilt. Endpoint and saturated knots may be rejected by the native library without modifying the curve. The nearest-parameter search is bounded numeric search across native knot intervals. UI threshold is 12 logical screen pixels. The native insertion API is atomic on error. Coordinate/weight/color edits do not discard saved knots; explicit topology edits may.

## Rasterization

NURBS and colored curves use `PreparedCurve`; ordinary Polygon uses the existing float CPU polygon renderer. The native colored style controls width, offset, color interpolation and cross-section opacity. Stroke/fill can be independently disabled. Render in global ROI coordinates, with conservative hull plus stroke/offset/AA padding, clipped to the effective Crop. Uniform paints retain linear float precision by using white coverage masks. Colored stroke currently uses native premultiplied RGBA8/sRGB converted to linear premultiplied float; no HDR colored vertex support yet. Before CORE-R10, preparation was reused within a request only; CORE-R10 adds the bounded prepared-geometry cache described above. Native strip sampling and viewer interaction performance have not been benchmarked.

## Host integration

`composecraft-runtime::request_layer_data` reuses the embedded branch's float source/executor setup to inspect the actual upstream structured packet in remote mode. Standalone host uses the regular executor and `request_data_frame`; both query the specified source output index. All mutations remain document operations through `graph.set_op`. UI lives in CC R12.49. AniCraft has no source delta here; keep its existing lockfile until a deliberate integration upgrade.

## Verification

CN.002 declarations inspected in the supplied source archive: ControlPoint.color, NurbsPath::{with_topology,insert_vertex,set_control,knots,evaluate}, ColorStroke/Profile, StrokeStyle, PreparedCurve, raster::Request. TOML workspace inheritance and ZIP contents checked. Regression tests added for exact geometry through insertion, JSON and Pan, spline domains and a named source -> Pan -> input PolyCurve packet/render with both paints disabled at source. Rust compilation, tests, and GUI execution are not available in the authoring environment. Run `scripts\\build\\check.cmd` before publishing or updating consumers. CORE-R06 is the last confirmed passing test baseline.

## CORE-R26 multi-block and native CN.007 JSON

PolyCurve supports ordered independent layers with separate merge modes. CN.007 JSON is parsed/serialized by the core without file access; applications own their paths, storage policy and updates. Each imported block contains the full native `CurveFile` (native, pasted and Debris records), with a separate editable root control facade. Debris phases are evaluated using `DebrisFrames` before premultiplied blending. See `docs/progress/2026-12-01-core-r26-polycurve-cn007.md` for the validation boundary.
