# CORE-R52 — Particle Render source behavior

ParticleRender adds `apply_to_input` (defaults to `true` for older graphs), `fallback_width` (1920), and `fallback_height` (1080). With apply enabled, the node composites its particles over a raster from optional input 2 or input 1, using the existing blend operation. With apply disabled, it renders the particle source alone on transparent pixels. In all modes the resulting packet retains the particle system for downstream processing. Output size resolution honors fallback dimensions if raster inputs cannot establish size. The fields are validated and serialized in the shared core graph.

Regression tests cover an independent particle source render and legacy serialization. Core and consumer compilation on Windows and the Git dependency bump remain unverified.
