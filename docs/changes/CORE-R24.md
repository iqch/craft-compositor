# CORE-R24 — PolyCurve Raster and bindings

This is a candidate patch; it has **not** been compiled or tested with Cargo in the packaging environment.

## PolyCurve

- `Source` remains socket 0; independent `Raster` is socket 1.
- Raster is sampled in native-curve arc-length/normal coordinates for colored stroke mode. Pixel data remains linear premultiplied RGBA float.
- The ROI uses global scene coordinates so independent ROI render bands share a texture mapping.
- The existing no-Raster behavior is unchanged.
- GraphWire expands a legacy one-input PolyCurve to 2 inputs, preserving Source and the output selector.

## Bindings

- Scalar: `Node.parameter` or `$context_name`.
- Array: `First.value, Second.value` etc. Positional count must match flattened target component count.
- Array: `Node.parameter` or `$array` still reads a whole typed array.
- Array: `Node` looks up corresponding component parameters on that provider node.
- Color components: `red/green/blue/alpha` or `r/g/b/a` (both sets and mixtures permitted), for RGB or RGBA as appropriate. Vectors use `x/y/z/w`. Color is inferred from built-in color parameter semantics and OFX `OfxParamTypeRGB`/`OfxParamTypeRGBA` metadata.
- Circular references, absent components, ambiguous provider-node names or mismatched lists are resolved using the existing typed-zero fallback.
- No schema change: original binding strings survive serialization.

## Required local checks

Run `cargo check --workspace --all-targets`, `cargo test --workspace --all-targets`, `cargo test --workspace --doc` and report any warnings. Exercise old scene save/reopen, colored strokes with/without Raster, transparency and partial ROI; inspect OFX RGB/RGBA source bindings.
