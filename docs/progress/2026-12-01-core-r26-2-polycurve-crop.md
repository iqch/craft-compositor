# CORE-R26.2 — PolyCurve stack crop regression

## Source of failure

The 2026-12-01 14:29 release log for CORE-R26 showed successful `cargo check` after Craft NURBS `main` refresh, but the test stage failed in two pre-existing `composition-engine` tests:

- `nurbs_packet_respects_roi_and_preserves_control_data`: zero-stroke native fill had crop `[6, 6, 34, 34]` rather than `[7, 7, 33, 33]`.
- `diagonal_square_cap_survives_crop_and_roi`: the crop of an ordinary thick diagonal polygon expanded to the full image, losing meaningful crop metadata.

The regressions came from a new uniform `stroke_width * 4 + 2` padding in the CORE-R26 PolyCurve stack code. In addition, the bounding box included disabled primary blocks and did not use the actual per-block stroke cap/join settings.

## Change

- Restore the geometry-aware padding rules for an individual non-imported PolyCurve block (fill/stroke visibility, antialiasing halo for native curves, square caps, miter joins and colored offset).
- Union only enabled blocks, honoring their own stroke width, join and cap.
- For a full imported `CurveFile` or native path with independently positioned pasted geometry, preserve conservative full-extent metadata; do not incorrectly crop Debris based only on root controls.
- Keep the new stack rendering, CN.007 serialized geometry, JSON and Debris untouched.
- Use `CurveMode` in the helper, eliminating the reported unused-import warning.

## Regression checks

Added unit tests for square diagonal caps, the 1-pixel halo of a filled NURBS with no stroke, and enabled/disabled curve-block bounds. The original failing tests in `crates/composition-engine/src/pull.rs` remain unchanged.

The patch has been inspected statically and boundary arithmetic was checked independently. Cargo and Windows GUI execution have **not** been performed in this environment; run `scripts\build\check.cmd` followed by `scripts\build\build.cmd` on the owner's machine. The release wrapper may commit and push after all verification steps; use check mode first.
