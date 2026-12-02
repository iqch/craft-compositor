# Craft Compositor R13 — ExternalSource native curves

Input baseline: compositor.12.zip (Craft Compositor source). Apply to repository root.

- Dedicated NodeOp::ExternalSource, serialized as kind `external_source`, no inputs, three standard typed outputs: `Raster + Curves` (index 0), `Raster` (index 1), `Curves` (index 2).
- New `native.curves` packet channel, Arc<Vec<craft_nurbs::CurveFile>>, without loss of authored controls or RGB at zero alpha.
- Mixed output returns raster and native geometry in one packet; Raster-only strips native geometry; Curves-only has no raster and does not wait for raster ROI.
- Registry, core graph port persistence/validation, read kernel, engine sources, branch runtime and embedded template integration.
- Existing ImageInput and Read retain their old contracts. Graphs using the new node require this new version of the runtime.
- Native CurveFile rendering via the existing PolyCurve adapter is added to the basic kernel as an independent native mode, not a proxy PolyData authoring format.
- Rust regression tests for port serialization and independent channels. Not executed: Cargo/rustc unavailable in this environment.

Limitations: host must supply frame data; Stage/render in AniCraft and composition routing are not completed here. Curve-only output currently requires an ExternalSource provider implementing the separate `read_curves` method. No automatic rasterization on the Curves output.

Check locally (after dependency resolution): `cargo check -j 8` and `cargo test -j 8`.
