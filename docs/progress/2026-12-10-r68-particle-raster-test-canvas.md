# Craft Compositor CORE-R68 — particle raster test canvas correction

Date: 2026-12-10 00:34:04 +0200 Europe/Chisinau.
Base: CORE-R67.

## Windows R67 failure

`cargo check --workspace --all-targets --jobs 8` succeeded. In `cargo test --workspace --jobs 8`, the `composition-engine` suite passed 60 tests and failed exactly one: `pull::temporal_contract_tests::particle_render_keeps_source_raster_at_each_roi`.

The test constructs a Background with width=8 and height=10, but uses the shared `executor(graph, render)` helper. That helper sets `RenderSettings::for_output(output, 3, 2)`, so requesting the 8×2 ROI at y=2 is invalid for the configured canvas (3, 2). This is a test-fixture configuration error, not evidence of an incorrect render.

## Correction

- Use a dedicated `PreparedGraph` with `RenderSettings::for_output(render, 8, 10)` and `PacketExecutor` in the affected test.
- Preserve both requested ROI bands (`y=2` and `y=6`), the expected 16 pixels per band, and the background pixel assertions.
- Do not change engine evaluation logic or particle kernels.
- Update root REVISION and runtime SOURCE_REVISION to `CRAFT-COMPOSITOR-CORE-R68`.

## Verification

Source-byte baseline was compared with the supplied R67 ZIP. The changed test has an explicit 8×10 canvas and both checked ROIs fit it. Delta ZIP members and CRC were validated. Rust/Cargo are unavailable in the authoring environment; the newly corrected test and release build remain unexecuted here.

Apply over CORE-R67. Run your usual build/publish pipeline only after tests pass on Windows.
