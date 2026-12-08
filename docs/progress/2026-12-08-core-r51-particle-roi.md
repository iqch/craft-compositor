# CORE-R51 — particle feedback raster ROI

Cause: Particle Emit and Simulate requested a 1×1 upstream probe raster for state but cloned that raster into their output Packet. A full-frame Viewer request then failed on the 1×1 ROI (`node 14 returned a raster which does not cover its requested ROI`).

Fix: Keep typed geometry, matrices and particle channels while removing sampled Raster/RasterInfo/Dirty channels from geometry-only stages. Particle Render creates the requested raster and optionally blends with its explicit background input. Push/Pull and fallback_frame are unchanged.

Regression coverage: direct Emit/Simulate/Render test and runtime Transient Merge→Particle Render→Viewer feedback-like graph.

Verification status: static source/API and ZIP comparison only, Cargo/Rust not available in the current environment.
