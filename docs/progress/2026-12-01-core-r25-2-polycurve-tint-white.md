# Craft Compositor CORE-R25.2 — texture tint and white PolyCurve controls

Date: 2026-12-01T05:33:31+02:00

This is a focused incremental correction over CORE-R25/CORE-R24.1. It is **not** the planned full CORE-R26 (curve layers, CN.007 CurveFile and live Debris evaluation).

## Changes

- `nurbs_raster.rs`: when a texture is connected to colored NURBS, multiply the texture premultiplied-linear RGB **and** alpha by the corresponding colored-stroke premultiplied-linear RGBA; previously only colored-stroke alpha was used and vertex tint was discarded.
- `drawing.rs`: `PolyData::default()` produces opaque white RGBA for every starting control vertex; newly inserted colored controls also default to opaque white. `PolyVertex::new` continues to represent a vertex without an explicit per-vertex color, so existing imported and user-authored geometry retains its old semantics.
- `lib.rs`: new `PolyCurve` nodes start with white stroke, making the default stroke consistent with the default controls.
- Added regression tests for texture tint and default/inserted white vertices. Existing texture/ROI tests are preserved.

## Boundary and follow-up

No `Cargo.toml`, `Cargo.lock`, schema, CLI or GUI changes. Existing saved node operations retain their serialized colors. The missing CN.007 and multi-layer support are **not** implemented by this delta. A later revision must integrate an entire validated `CurveFile`, including all Debris phases and dependencies, and render them rather than merely store the JSON. The ComposeCraft layers UI and importer/exporter will need a paired delta at that point.

Static source/delta checks performed. Rust toolchain is unavailable in this environment. Run `scripts\build\check.cmd` followed by workspace tests locally and report errors/warnings. No commit or push was performed.
