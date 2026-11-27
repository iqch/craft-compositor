# CORE-R16 — independent curve packets, Region and SDF Meta

Requires the already verified CORE-R15 / craft-nurbs CN.003 baseline (the operator published CORE-R15 as b15514b; CN.003 was resolved to 2ba2b47b). The shared NURBS sampler is unchanged.

## Packet contracts

PolyCurve has two fixed outputs. Output 0 preserves raster, raster info, curve and spline channels for old graphs; output 1 contains only the evaluated native curve, its available spline profiles and the standard dirty stamp. Local/EditedInput reads the local curve; Input reads upstream geometry, preferring the dedicated curve port on another PolyCurve. Direct geometry requests canonicalize their cache key to a single 1x1 request per frame, never invoke the curve rasterizer and do not require raster size metadata. Mixed upstream kernels that do not expose an independent geometry port may still need a one-pixel probe. Disabled auxiliary ports remain unavailable. Old connections to port 0 are unchanged; port 1 is serialized and preserved.

`PolyData.fill_rgba` is optional straight linear RGBA from the evaluating node's enabled Fill; absent means no fill, not default white. It travels through transforms and curve packets. A live PolyCurve applies its own fill settings to incoming geometry; Edit input copy can import upstream fill. The native controls, weights and profiles remain independent from rasterization.

## Region (curve_region)

Outer and Inner must each contain a closed contour, with at least three control vertices. Both Polygon and native NURBS use the shared `craft_nurbs::region::Field`. The Feather profile is the library's inner-distance fraction: default 0 -> 1 alpha, 1 -> 0 alpha. Interior of Inner within Outer is opaque; outside Outer is transparent. No stroke. Fill is straight linear float RGBA. The first input optionally supplies a background raster and its format/crop for the existing Apply to input and merge controls. Geometry-only connections use fallback dimensions. Missing inputs produce transparent output (or background if enabled); malformed connected contours return an error.

## SDF Meta (sdf_meta)

Inputs 1..64, default 2, weights default 1 per input; reducing input count drops only removed sockets. Positive weights add, negative subtract, zero skips field evaluation. Radius in output pixels (default 50), threshold (0.5), contour detail (128, 32..256). The shared `craft_nurbs::sdf_meta::Field` implements Pixar / RiBlobby. Each input accepts one curve or an array of curves (total maximum 64); field inputs must be closed. The geometry array contains original evaluated curves with fill attributes, not the extracted SDF boundary or a baked bitmap; component weights belong to this node and are not included in the array. Output 0 is raster only; output 1 is the array only (plus dirty metadata), without field or raster evaluation. Fill blending uses the library's SDR color contract, with linear premultiplied float32 output. Unfilled curves can influence shape but contribute no fill opacity; HDR source colors are clamped for SDF blending. Detail controls path flattening tolerance rather than an extraction mesh resolution. No outline/stroke is generated.

Both field nodes evaluate global output pixel coordinates with a 2x2 subpixel pattern; prepared immutable field caches are bounded to four entries each. The CPU path samples the shared field directly; real-time performance on complex HD/4K graphs, visual parity, concurrent behavior and actual Windows compilation are not yet measured. Region and SDF use the previous geometry conversion tolerance, not adaptive Colored NURBS sampling. Pan's raster mathematics is unchanged; the new curve-array channel is transformed alongside existing single-curve data.

Regression tests cover no raster source access on PolyCurve's geometry output, cache reuse across ROI, Region feather and tile identity, SDF color propagation and independent array, graph roundtrip and dynamic sockets. They have not been executed in the patch authoring environment.
