# CORE-R26 — PolyCurve blocks and CN.007

## Contract

`NodeOp::PolyCurve` retains a mandatory primary curve and owns `extra_curves`, an ordered, bounded list of additional `PolyCurveLayer` records. Every block has visibility, a compositing operation, independent fill/stroke controls, and optionally an embedded full `craft_nurbs::CurveFile`. Its `file_path` is a host-controlled source/target locator and is not dereferenced by the rendering engine.

The core API `parse_polycurve_bundle_json` validates and imports CN.007 JSON into an editable root `PolyData` facade **and** an unchanged native bundle. `encode_polycurve_bundle_json` produces validated CN.007 JSON, preserves additional native curve sources, pasted subtrees and the complete Debris graph, and applies eligible root-control edits. The portable core does not perform host file I/O.

`composition-node-basic::drawing` rasterizes each enabled block in order, compositing in premultiplied linear RGBA. Imported bundles render their visible native curves and Debris bindings. Debris phases use the source and reference paths with `DebrisFrames`, projecting anchors where the stored list is empty and materializing against the binding's base path. Adjacent phase images are interpolated using the Debris blend coordinate; source dependencies are resolved recursively and cycle constraints are validated by `CurveFile`. This path is new and requires visual validation for nested/periodic/pasted reference cases.

The original `Source` input and separate `Raster` input remain. Non-imported Colored Curve blocks use the existing NURBS texture path and preserve vertex RGB tint and alpha. New controls default to opaque white as in CORE-R25.2.

## Validation

Added Rust tests in `curve_stack.rs` for native JSON round-trip, basic Debris graph rendering and multi-block raster shape. The patch was checked structurally but Rust tests and interactive validation were **not** run in the authoring environment. In the user's Windows checkout, first update Craft NURBS from its published `main` containing CN.007; an old lockfile using 0.22.0 cannot compile the new API.

Suggested local checks:

```
cargo update -p craft-nurbs
scripts\build\check.cmd
cargo test --workspace --all-targets
```

The application update is required to make block manipulation and host-owned JSON file I/O accessible in the GUI. Do not commit or push automatically. Preserve existing `target` and binaries.
