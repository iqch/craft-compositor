# CORE-R84 — Solid raster format discovery

The supplied R83 Windows build log reports successful workspace check, 26 OFX tests, 52 runtime tests, 113 core tests and 71 of 72 engine tests. The remaining engine regression `deferred_statistics_cover_fused_transforms_colors_constants_and_viewer` fails with `Raster FX 5 source has no raster dimensions` before its pixel and statistics assertions. Release build and subsequent stages were not reached.

`BasicKernel::output_descriptions` leaves Solid dimensions unspecified because the kernel has no project settings. The deferred planner already assigns the project canvas to Solid, but `PacketExecutor::output_descriptions` did not. Pan and FourPoints inherit the unspecified dimensions; Flip rejects that format. Resolve Solid's raster dimensions from prepared render settings at format discovery, without allocating or evaluating pixels. Do not weaken the downstream raster FX validation or invent dimensions for unrelated nodes. The existing regression additionally asserts the declared raster dimensions at Solid, both Pan nodes, FourPoints, Flip, Exposure and Blur; the original image and statistics checks remain intact.

Root REVISION and runtime SOURCE_REVISION advance to R84. No GUI/API change. Rust toolchain unavailable in the authoring environment; Cargo checks and tests for R84 remain pending.
