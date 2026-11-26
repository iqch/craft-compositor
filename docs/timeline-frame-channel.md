# ComposeCraft Timeline frame channel

## Source of truth

`apps/composecraft/src/timeline_channel.rs` contains the invisible `timeline.frame` event source. Its current frame is the GUI's only mutable playhead state. Scrubbing, stepping, frame number edits and forward/backward playback call the same `TimelineChannel::set_frame` entry point, even when the Timeline overlay is hidden.

A frame event contains the integer frame number, an increasing revision, and a wall-clock timestamp in Unix nanoseconds. Publishing the same frame twice does not generate a duplicate event. A new subscriber immediately receives the current frame. The channel broadcasts changes to all subscribers and drops disconnected receivers. A GUI component can unsubscribe by subscription ID.

The Timeline channel is not a graph node and is never serialized into a composition script or displayed in the Node Graph. The GUI node editor is free to subscribe when it needs the current frame; the initial Read, Write and Viewer UI handlers opt in. Inactive UI subscriptions are released. Other node UIs remain independent unless they explicitly request the channel.

This frame event is distinct from the reserved per-output `dirty` channel used inside the calculation graph. `dirty` marks changes in a node output; `timeline.frame` reports the active GUI playhead position. Future animated parameter widgets can subscribe to the GUI channel without making timeline events graph data.

## Execution-time frame

`composition-engine::EvaluationContext` is an immutable evaluation-time context containing the requested frame. It is not persisted into the graph. It can be provided to `PacketExecutor::request_with_context`, `PacketExecutor::view_region_with_context`, `PacketExecutor::write_with_context`, `render_prepared_pull_with_context`, or `RenderEngine::submit_pull_with_context`.

The calculation graph still stores animation parameters, frame range, layout-independent node parameters and render format. An evaluation-time frame selects which point in that graph is requested. Cache keys already include the frame number, so ROI results are not mixed across frames. Existing functions taking an `i32` frame or using `prepared.render.frame` remain available as compatibility wrappers.

The current standalone GUI Viewer continues using the controller's `render_frame(output, frame)` API. It obtains that frame from the Timeline channel through `EvaluationContext`. Converting every old controller command to accept `EvaluationContext` directly is a separate migration, not part of this patch.

## Validation

- `scripts\build\build.cmd core-check` checks the new engine API without GUI.
- `scripts\build\build.cmd core-test` runs core tests, including frame-dependent cache entries.
- `scripts\build\build.cmd check` checks the GUI integration and runs the compile of GUI-facing types without creating a Release executable.
- A later GUI smoke test should verify scrubbing, stepping, playback with hidden Timeline, and Read/Write/Viewer inspector frame updates.

The patch was authored without a Rust toolchain in the authoring environment; successful compilation and interactive behavior remain to be confirmed on Windows.
