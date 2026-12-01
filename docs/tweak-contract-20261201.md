# Tweak and key insertion contract — CORE-R25 candidate

Craft Compositor provides two independent `Graph` operations in `crates/composition-core/src/binding.rs`:

- `preview_bound_tweak(id, parameter, value, frame)`: return a temporary *copy* of the graph with a bound parameter overridden for preview. Binding state and original graph are untouched.
- `key_bound_parameter(id, parameter, value, time)`: atomically write the scalar components of a bound value to source `AnimCurve` splines at the supplied time. A pre-existing key at that time is replaced; an unkeyable binding yields an error, not a silent destination override. The operation validates and swaps a private graph clone.

Both operations are generic (OFX, builtin, scalar and array parameters). Neither knows about a host or its UI. Sending temporary tweak events to AniCraft is an adapter responsibility, not a compositor-core dependency.

No changes to the raster packet model or saved `Graph` wire format. Local Cargo tests are needed before merging this candidate.
