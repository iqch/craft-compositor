# CORE-R73 — typed coloured `geometry:points` transport

* Accept `[x,y,r,g,b,a]` context values in ExternalSource as `Channel::PointRgba {position, rgba}`, in addition to the unchanged two-component Point form.
* Preserve named aliases (`NAME` and `points.NAME`), context position bindings, read-only typed channels, Particle Emit color inheritance and no-raster curve-only outputs.
* Reject malformed, nonfinite, and out-of-range colored values with the same deterministic zero-point fallback used by legacy malformed inputs.
* Tests cover colored and plain points in one snapshot; Rust/Cargo and consumer GUI validation pending.
* Host authoring: AniCraft AC-R217 sends the current MovieClip Tint RGB and normalized amount as alpha without adding a point-color widget.
