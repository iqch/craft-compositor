# Craft Compositor R14 — ExternalSource raster ROI and curves handoff

Baseline: R13 patch `craft-compositor-R13-20261202_0923.zip` applied on `compositor.12.zip`. Apply these root-relative files over the current craft-compositor source tree. Do not rename or reset your repository.

## Reason

`cargo test --workspace --jobs 8` failed in `composecraft-runtime::tests::embedded_reader_exposes_native_curves_and_pixels_in_the_same_packet` because `request_data_frame` requests a 1x1 ROI, while the combined host API promises a complete raster. The build also warned that `BoundaryMode` is unused in production code.

## Changes

- The `request_layer_data_with_native_curves` API asks for full native raster dimensions on any output declaring `RASTER_CHANNEL`, with a 67,108,864-pixel bound. Geometry-only outputs continue to use metadata-only requests (without requiring raster tiles).
- The `ExternalSourceKernel` combined output merges separately supplied `read_curves` geometry if its host `read` packet only contains raster. Raster-only output remains raster-only; curves-only output remains geometry-only.
- Move `BoundaryMode` import into the test module, eliminating the build warning without breaking test compilation.
- Strengthen the previous failing 2x2 regression and add a three-port roundtrip test using differently colored pixels.
- The existing two-channel IO-kernel test now specifically verifies separate raster and curves delivery.

## Files

- `crates/composecraft-runtime/src/lib.rs`
- `crates/composition-node-io/src/lib.rs`

## Verification

Static diff and ZIP integrity checked. The build/test results from the user's 2026-12-02 log are valid only for R13, **not for R14**. Cargo/rustc are not available in the patch-generation container.

Suggested Windows commands from the `craft-compositor` repository root:

```powershell
cargo check --workspace --all-targets --jobs 8
cargo test --workspace --jobs 8
```

Once both succeed, proceed to the release build as needed (up to 4 jobs for release).
