# Craft Compositor

Shared, GUI-independent Rust composition library extracted from ComposeCraft R12.46 (runtime R12.45) and used by ComposeCraft and AniCraft. Initial extraction: **CORE-R01**. License: MIT OR Apache-2.0; vendored OpenFX API headers retain their own license notices.

## Workspace

- `composition-core`: graph, script, raster formats, packet-related model, geometry and colors.
- `composition-node-api`: pull evaluation and packet contracts.
- `composition-engine`: native raster evaluation, scheduling, caching, dirty propagation and render execution.
- `composition-node-*`: node kernels and registry.
- `composition-io-files`: file sources/sinks.
- `composecraft-ofx`: native OpenFX host, including C sources and headers.
- `composecraft-runtime`: library entry points for embedded FX, branch rendering, and ordinary Viewer/Writer I/O.

No GUI, egui, Python, application documents or process orchestration. ComposeCraft retains the controller, presets, UI, CLI and PhotoCraft session transport; AniCraft retains its stage, document and editor integration. Both use this same engine. Application-specific boundary names in the existing embedded compatibility adapter are preserved.

## Build and test

```powershell
cargo check --workspace --all-targets
cargo test --workspace
cargo run -p composition-engine --example scanlines
```

Native OFX compilation requires a C compiler. `craft-nurbs` is fetched from its Git repository. The first Cargo invocation creates the workspace lockfile; commit the resolved lockfile after verification. External OFX plugin installation is optional for synthetic fixtures and required for actual plugin tests. No binary plugins are included.

## Consumer integration

See [migration and updates](docs/consumer-integration.md). Keep crate and public Rust API names stable. The application lockfiles are independently resolved; both must select the same engine commit. The historical subsystem documents in `docs/` describe the implementation at extraction, and may contain old ComposeCraft workspace paths or superseded notes. The workspace boundary described here takes precedence.

## PolyCurve / Craft NURBS

CORE-R08 extends the [native PolyCurve contract](docs/polycurve-nurbs.md) with named incoming geometry, knot-preserving refinement, colored profiles, spline packets and Pan geometry. The delta includes CORE-R07 changes. Validate the core before advancing app dependencies.

CORE-R09 adds independent stroke caps for PolyCurve. See the sampling follow-up in [the PolyCurve contract](docs/polycurve-nurbs.md).
