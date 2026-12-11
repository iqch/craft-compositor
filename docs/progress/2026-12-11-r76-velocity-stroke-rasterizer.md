# CORE-R76 — Centered antialiased velocity strokes

- Projection produces symmetric ends around the transformed particle position, with stroke length determined by `velocity_scale` and width by particle size × `size_scale`.
- Rasterization uses signed distance from pixel centers to the finite line segment, 1 px edge coverage and round end caps. The scanline bound minimizes work for narrow diagonal strokes while retaining the existing 64-row independent stripe bins and deterministic particle ordering.
- Streak falloff is linearly interpolated between center (1) and both ends (`streak_falloff`, from 0 to 1). At 0, both ends fade to transparent. At 1, there is no longitudinal fade. No peak-position parameter is used in rendering. The historical `streak_center` field remains deserializable and serializable, preventing changes to existing project schemas.
- Valid falloff range is 0–1. Old stored values above 1 are normalized to 1 during JSON deserialization.
- PolyCurve no longer uses its historical `GeneratorOptions.use_crop` value when clipping generated curves; Shape, Gradient and other generators retain their behavior.
- Source tests cover circle gradient preservation, centered stroke falloff, thickness and edge antialiasing, stripe-parallel parity and existing packet behaviors.
- This is a source candidate. Rust/Cargo and Windows integration tests are not available in the authoring environment.
