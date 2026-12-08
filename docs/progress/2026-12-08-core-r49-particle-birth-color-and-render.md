# CORE-R49 — emitter color inheritance and particle raster compositor

- Fixed curve emission: NURBS path is evaluated and sampled instead of emitting on the control polygon. Position is weighted by sampled arc length and normals follow the sampled tangent.
- Inherited color is sampled from curve controls (linear RGBA; native encoded sRGB decoded) or from a raster pixel unpremultiplied from RGBA. It is multiplied by the emitter color, including alpha.
- Color remains a mutable particle attribute, to be processed by future simulation nodes.
- Particle Render has an optional raster background input plus a blend operation, default Over. Geometry-only input renders on transparency.
- Backward compatibility: old JSON lacking operation defaults to Over; graph migration appends an empty optional raster input to old render nodes.
- Output image dimensions derive from the supplied raster when possible, otherwise the project canvas.
- Added coverage for real NURBS contour sampling, curve/raster colors, compositing, and previous graph schema.

## Validation

Source inspected and archive integrity verified. Cargo/rustc are not available in the current execution environment, so a complete build and the declared Rust tests have **not been run**. Color sampling along a NURBS is currently parameter-based interpolation of controls and may differ slightly from the Colored NURBS rasterized gradient; validate visually before claiming pixel-exact parity.
