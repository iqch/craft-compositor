# Craft Compositor CORE-R21 — pattern spatial transform

- Adds `PatternSettings.rotate` (degrees) and `PatternSettings.offset` (`[x,y]` field units).
- Both default to neutral values for existing graphs through Serde defaults.
- Delegates all transformations to the published `craft_patterns::Sampler` API: Zoom → Rotate → Offset.
- Preserves original absolute ROI coordinates, period, frame/subframe contract, typed vector components and Displace amplitude.
- Adds host serialization, finite-value validation, scalar and three-vector ROI tests.
- Depends on **published** Craft Patterns CP-R07 (0.3.0) in GitHub `main`. The host does not vendor its source.
- Publish CP-R07 first; host Cargo's existing pre-build Git update will acquire the new version.
- Static inspection only here; compilation is pending on the owner's Windows workstation.
