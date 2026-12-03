# Craft Compositor CORE-R15 — Grade / ColorCorrect

Date: 2026-12-03. Source base: user-provided `ccomp.R14.zip`.

## Scope

The existing **Grade** and **ColorCorrect** nodes are extended directly; there are no legacy duplicate nodes and no noise or LUT generators in this revision.

Both operations now declare **two raster inputs**, `Source` and optional `Mask`. A missing mask means full effect. The mask selects `luma` (linear Rec.709), `red`, `green`, `blue`, or `alpha`; `mask_invert` reverses coverage. RGB masks use straight RGB from premultiplied float32 RGBA; alpha uses the original alpha. All mask values are clipped to 0–1 after sampling; `Mix × mask` controls correction strength. The source image's alpha is never changed. Input 2 is evaluated with the same ROI as input 1, so scans and full-frame requests agree. A connected mask with a mismatched ROI is an explicit render error.

Existing serialized graphs with one Grade/ColorCorrect input are automatically expanded with an unconnected `Mask` port during `Graph` deserialization. Existing operation parameters remain readable through serde defaults. This migration is for old graph data only, not a parallel implementation of old node algorithms.

**Grade:** keeps Black/White Point, Lift, Gain, Multiply, Offset, Gamma, independent RGB values, clamps and Mix. Signed-power gamma is used for negative/HDR inputs when clamps permit; the new mask scales Mix.

**ColorCorrect:** adds Pivot, Temperature and Tint, soft Shadows/Midtones/Highlights per-channel gains, and per-zone saturation multipliers. Zone weights are evaluated from *original* linear luminance using soft transition windows. The result is float32 linear RGB and supports HDR and negative values (no implicit clamping). The operation is intentionally mathematical and not claimed as an ACES-compliant chromatic adaptation.

## Tests added (source-level, not run here)

- Mask channel extraction, mask invert, clipping HDR, unchanged alpha, smooth zonal controls and deterministic blending.
- Graph sockets, old-graph input migration and default mask values.
- Grade and ColorCorrect evaluation over a non-origin ROI using a separate raster mask, including zero/full mask semantics.

## Consumer build order

Publish the tested Craft Compositor CORE-R15 changes to GitHub main first. Then refresh the ComposeCraft dependency from GitHub main and apply ComposeCraft R96. Do not vendor or pin a local copy of the core. Existing `Cargo.lock` is a resolved snapshot, not a permanent version lock.
