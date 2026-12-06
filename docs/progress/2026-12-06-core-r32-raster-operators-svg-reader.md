# Craft Compositor CORE R32 — Raster operators and SVG Reader

Based on CORE R31. The following six serializable operations were added to `composition-core` and registered in `composition-node-registry`:

| Node | Input/output | Operation |
| --- | --- | --- |
| `ChannelShuffle` | Raster → Raster | Channel mapping using characters `R G B A 0 1`. `A` emits one logical A channel (grayscale preview); four-letter masks such as `AAA1`, `R00A`, `G001` yield an RGBA raster. The raster backing remains Pixel RGBA32F. |
| `AlphaMult` | Raster → Raster | Explicit RGB × alpha or RGB ÷ alpha; metadata marks the result premultiplied or straight. Zero-alpha unpremultiply yields zero RGB. |
| `Flip` | Raster → Raster | Independent horizontal/vertical flips; remaps ROI to the mirrored source region. |
| `FourPoints` | Raster → Raster | Projective perspective mapping of the input's TL, TR, BR and BL corners to four destination points expressed in normalized canvas coordinates. Backward mapping and bilinear sampling. Invalid/degenerate quadrilateral rejected. |
| `Symmetry` | Raster → Raster | Mirror across center→axis or circular sector replication. Normalized center/axis points. Central mode uses 2–128 sectors; for even sector counts `sway` reflects alternating sectors. `source_left` controls the reference side. |
| `Line` | Raster → Raster | Line defined by two points in canvas pixels. Before/between/after sections can be independently enabled, with width, RGBA color, selectable Merge operation and transverse opacity profile. |

SVG files are supported as **raster input** through the normal Reader node using `resvg` 0.47, with sRGB → linear, straight-alpha → premultiplied conversion. No SVG-to-Craft-NURBS conversion is performed, and Writer does not export SVG. The Reader applies an SVG source-size limit of 16 MiB and a rasterization budget of 16,777,216 pixels (each axis at most 16,384). The SVG reader rasterizes once per cache entry, then crops ROI slices as required.

Limitations and follow-up:
- Geometric transforms operate within the existing output canvas. FourPoints does not resize it automatically, and mapped pixels outside the canvas are clipped.
- FourPoints and Symmetry request the complete source raster for each evaluation stripe; improve inverse-mapping ROI analysis in a later optimization.
- Premultiplication and unpremultiplication are explicit numerical operations. Other built-in kernels ordinarily expect premultiplied RGBA, so unpremultiplied output should be re-premultiplied before regular compositing.
- ChannelShuffle one-letter format changes logical component metadata while retaining four floats per Pixel; legacy consumers must respect metadata for one-channel output.
- The Line opacity profile currently uses eased interpolation between control points rather than the existing cross-stroke spline evaluator.

Added behavior tests in `composition-core`, `composition-node-merge` and `composition-io-files` for round-trip serialization, shuffle patterns, alpha round-trip, homography, symmetry, line segmentation, ROI flipping, and SVG partial decoding.

No source dependencies were changed beyond introducing `resvg` for SVG decoding. The Cargo.lock must be updated by the owner's build/publish script. No Rust toolchain was available in the patch-authoring environment: compilation and test execution remain unverified.
