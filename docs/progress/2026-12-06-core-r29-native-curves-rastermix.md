# CORE R29 — Native curves and RasterMix

## Native curves in a layer FX

`ExternalSource` continues to expose its three established outputs: combined `Raster + Curves` (port 0), raster-only (port 1), and native-curve-only (port 2). `native.curves` is a typed packet channel containing Craft NURBS `CurveFile` bundles, not rasterized geometry. Both `ExternalSource` and the newly registered `CurveSelect` have an `excluded` list of authored curve names. Filtering only affects that typed channel and does not modify a source object's geometry. `CurveSelect` has one curves input and one curves output. Selection is stored in graph JSON and passed through on rendering, including the embedded AniCraft runtime.

## RasterMix

`NodeOp::RasterMix { mix, mask_channel, mask_invert }` is a new raster-only operator, with inputs A, B, Mask (optional) and one raster output. Default `mix = 0.5`, mask channel Luma, inversion disabled. The effective coefficient is `clamp(mix × mask, 0, 1)` when a mask is connected and `mix` otherwise. Pixels are blended componentwise in scene-linear premultiplied RGBA, including the alpha channel. At mix=0 A is unchanged; at mix=1 without mask B is unchanged. There is no Over composite or implied foreground/background ordering. Sampling outside each input's ROI or crop is transparent. Canvas/output format is inherited from A, or B if A is absent; the output crop includes both sources when blending requires both. Mask Luma uses straight linear Rec.709; Red, Green, Blue, Alpha and Invert are selectable.

## Validation and compatibility

The new enum variant is backward compatible with existing graph JSON but older binaries will not understand it. The graph validates finite `mix` in 0..=1. Added unit tests for premultiplied RGBA mixing, mask scaling and graph serialization, plus kernel tests. Source-only inspection completed; Rust/Cargo was not installed in the patch environment, so compilation/tests are unverified. Publish/verify CORE R29 before updating consumers' Git-locked dependency.
