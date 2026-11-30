# Execution Context — CORE-R19 foundation

## Contract

Every valid prepared script has one implicit logical `Context` node, including old scripts and newly created scripts. It is not an image operator and has no image ports, user-assigned ID, or independent lifetime. Look it up by the dedicated `PreparedGraph::context_node()` / `context_node_at(render_frame)` API, not by searching the regular `Graph::nodes()` list or the names of user-created nodes. The editor may present this logical object as a special Context node in a future host revision.

`Context.frame` is an `i32`. `Context.time` is a finite `f64`. In addition, the host supplies an arbitrary JSON object of named fields, including strings, integer/floating numbers, booleans, arrays, objects and null. No fixed field count is imposed by this core type. The reserved names `frame` and `time` cannot be overridden by the additional object. Reject non-object values and empty/control-character field names. Do not use `target` as a reserved parameter.

Time units: the proposed standalone convention is elapsed seconds, with zero at `render.first_frame`, computed as `(frame - first_frame) / frame_rate`. The explicit host time is accepted as supplied, including fractional/subframe values and negative times; the core does not reconstruct it from the integer frame. Both hosts must agree on the scene-frame origin and time convention before releasing host integration. The graph-only branch preview API has no project-rate argument; without an explicit Context it uses one-based frames at the existing default 24 fps. The separate existing integer `render_frame` still controls Reader, animation tracks and OFX in R19. It is not replaced by Context.frame.

## Host API

```rust
use composecraft_runtime::{ContextNode, render_with_metadata_and_context};
use serde_json::json;

let context = ContextNode::from_json(12, 0.475, &json!({
    "strength": 0.8,
    "shot": "S01",
    "enabled": true,
    "tint": [0.9, 0.2, 0.1, 1.0]
}))?;
let output = render_with_metadata_and_context(&script, width, height, render_frame, &context, &input_pixels)?;
```

`ContextNode::parameters()` includes both reserved fields and all supplied fields. `get(name)` returns `None` for a missing field, distinct from a JSON `null`. `fields()` returns the additional fields only. `frame()` and `time()` are typed accessors.

For lower-level users, `PreparedGraph::with_context_node` produces a prepared execution with the override applying only to `render.frame`. Other requested frames use standalone defaults. Construct a fresh prepared execution for each host sample; do not reuse an override across independent frames. `Graph::set_context_override` is also available on a mutable, private graph snapshot for the branch preview API. Serialized graph JSON does not contain runtime fields. Existing graph IDs, ports, node enumeration, and JSON format are unchanged. `PacketExecutor::context_node_at` and `UpstreamRequests::context_node(request)` expose the same snapshot to kernels. Container execution inherits the outer Context of the evaluated request. Each new executor has its own cache; runtime values are immutable for the lifetime of that execution. Different times at the same integer frame need different execution snapshots. Do not cache host results solely by integer frame.

## Consumer work, not implemented in R19

- AniCraft: add a multiline JSON-object field to each embedded composition FX instance, validate on apply, persist its values with the FX (not with the source graph), pass the actual scene-local integer frame and fractional scene time through all viewport/export/motion-blur paths. Different instances of the same graph have independent dictionaries. Replace the dictionary as a whole, rather than accumulating stale keys. Preserve the existing rendering-frame argument. Keep last valid parameters if invalid JSON is typed; surface a clear error. Check existing LayerFx storage size limit (4096 serialized bytes per ordinary field) before deciding the new field's limit.
- ComposeCraft: expose the special node and its dynamically typed fields in the editor, and deliver the effect's current Context to the external editor and its preview. No mandatory Python/Qt/GUI dependency in the core.
- Graph authors: define a way for ordinary node parameters to read Context fields (direct binding or expression references). R19 exposes the values to native/custom kernels only; it does not implement parameter expressions, automatic parameter links, or context-driven changes in existing built-in/OFX nodes. No context access syntax in graph files is established by this revision.
- Validate same-frame different-time results and concurrent effects, document save/reload, old scripts, missing fields, invalid JSON, nested containers, Reader/OFX frame compatibility, scene switching, and motion-blur subframes. Test both host applications after pinning the same verified core commit.

## Verification status

Added Rust regression tests for JSON typing, validation, implicit context on legacy scripts, serialization isolation, kernel access from concurrent independent executions, and compatibility of the old and explicit embedded rendering APIs. Rust compilation and execution of these tests must be completed before publishing. Use the non-publishing `scripts\\build\\build.cmd local` first; the default publishing pipeline can commit and push.
