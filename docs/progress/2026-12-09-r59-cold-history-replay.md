# Craft Compositor R59 — cold-history Pull replay

## Reproduced failure class

R57 preserved source channels when Push selected the fallback raster. R58 saved this combined packet and let Pull read it **if it was already in the cache**. However the GUI may evaluate frame 3, 4 or later before evaluating earlier frames. On an uncached Pull request, the R58 implementation returned only the fallback source packet, commonly Raster + RasterInfo + Dirty, losing particles and other channels even though Push would produce them when evaluated.

The old regression tests explicitly pre-rendered Push before querying Pull, so they could not detect a cold-cache Timeline jump.

## R59 contract

- Pull first reads the full typed packet for the target frame from the scoped temporal cache.
- If the target is in the project frame range but absent, and Pull has a **positive offset**, the engine evaluates missing Push frames in chronological order. It resumes after the latest available cached predecessor, if present. It then returns the computed target packet, even if the cache's byte limit prevented storage.
- Replaying a feedback graph across earlier frames is allowed; same-frame reentry stays prohibited.
- An offset-zero miss, an out-of-range history target, or an absent named Push uses the existing safe fallback. No channels are silently discarded from a present packet.
- In the presence of a long temporal gap, the first request may take longer while history is reconstructed. The temporal cache and max_frames limits remain unchanged.

## Regression tests

- `uncached_pull_replays_particle_feedback_before_rendering_requested_frame` uses Pull → Particle Emit → Particle Simulate → Push and queries frame 4 first, without priming frames 1–3. Requires the six particles born on frames 1–3 to survive and frame 4 to produce eight.
- `uncached_pull_preserves_point_and_forced_fallback_raster` verifies Point and fallback RGBA on a cold frame with fallback_frame=3.
- `same_frame_pull_miss_uses_fallback_without_recursion` verifies the zero-offset feedback guard.
- Existing expectations are updated to distinguish auto-computed history from genuinely absent history.

## Compatibility and validation

No public operation, JSON schema, GUI, scripts, or application-side changes. Source label is `CRAFT-COMPOSITOR-CORE-R59`; ZIP is `craft-compositor-R59-YYYYMMDD_HHMM.zip`.

Static source and ZIP checks only. Cargo/Rust compiler not available in the authoring environment; compilation, Windows GUI and real graph behavior require verification. ComposeCraft statically links the published dependency: update the Git dependency and rebuild, then confirm the engine revision in the window title or Diagnostics.
