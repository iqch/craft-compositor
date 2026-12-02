# Context, binding, AnimCurve — CORE-R21

Context is an implicit logical node. Each standalone graph persists `graph.context_fields`; each render may override it with a host ContextNode. `frame` (i32) and `time` (f64, frame coordinate) are runtime-owned, never user fields. JSON preserves integer, float, bool, string and array values. The host dictionary has a 1 MiB limit.

For each bindable parameter of a node, `bindings` maps its name to a provider string. A provider is `NodeName.parameter` in the same graph scope or `$field`, `$field[0]`, `$field.x` (x/y/z/w map to 0/1/2/3). Node names may not start with `$`. Empty binding removes it. Ambiguous names, missing sources, bad indices, cycles and incompatible types resolve to a typed zero, false or empty string; arrays use element-wise zero with the destination shape. Integers truncate toward zero; bool maps to 0/1 and nonzero numeric maps to true. Whole-array binding requires compatible shape. Structural fields and non-scalar JSON objects are not bindable. A node's own constraints still apply: invalid enum names or dimensions such as zero width may produce a render validation error instead of executing an invalid node. Original values and existing animation tracks are not rewritten by resolution.

AnimCurve is a parameter-only node with no raster ports. Its `time` input is bound to `$time` at creation; `splines` is an array of named scalar curves. Each has RGB color, ordered [x,y] points, own domain, independent pre/post `constant` or `slope`. The first interpolation implementation uses cubic Hermite with automatically calculated secant tangents. A spline is read as `NodeName.splineName`. Duplicate names in a node are rejected. Curve time is in frames (fractional values allowed). Renaming a provider does not rewrite existing binding strings.

The resolver is used by the packet execution path, output sizing and nominal-frame file source preparation. The latter must be revisited for multi-frame rendering with one reused executor, especially dynamically bound Reader paths. Parameter resolution is currently per lookup; future work can add a per-render immutable resolved snapshot cache. Existing keyframe animation is evaluated first; a binding overrides the result. Context is inherited by embedded containers; node-to-node bindings are local to a scope.

Check `cargo check --workspace --all-targets --jobs 8`, then `cargo test --workspace --jobs 8`. Added tests in composition-core and composecraft-runtime. The delta was not compiled in the authoring environment.

## Dynamic Ramp / PolyCurve binding projections (R15)

Ramp parameters are enumerated from actual stops: `point_1`, `rgba_1`
for the start, `point_2`, `rgba_2` for the end, and `point_3`,
`rgba_3`, etc. for its additional vertices. No synthetic parameters
are listed for nonexistent stops. An animation or binding targets the
authored vertex field, not a second copy of its data.

PolyCurve parameters expose independent indexed groups per curve:
`enabled_N`, `fill_N`, `stroke_N`, `stroke_width_N` (N begins at 1).
Existing control points in each block have `point_N_M`, `weight_N_M`,
and `rgba_N_M` when a vertex actually has an RGBA override.
N identifies the curve block; M identifies its current control point.
Indexing changes when the user reorders/deletes blocks or vertices.
Legacy whole-object parameter fields are retained for old scripts.

These synthesized names are projections into the current authored
operation. They do not persist duplicate vertex arrays. If a vertex
or block is removed, the name is no longer listed as bindable, and
existing stale bindings should be discarded by the editor upon commit.
