**Historical extraction/GUI-separation notes.** This article may use old crate/module names. Use [current architecture](current-architecture.md) and [consumer integration](consumer-integration.md) for the current Rust workspace.

> Current build update (`CC-OFX-PULL-R04`): `compositor-core`, `composecraft-core` and `composecraft-render` are no longer workspace members or dependencies. `composition-core` owns graph data; `composition-engine::PacketExecutor` owns execution, including the `composition-node-ofx` kernel. The table below records the earlier migration phase and is preserved as history.

# ComposeCraft: cgui / ccore separation

## Layout and compatibility

| Crate or executable | Responsibility |
| --- | --- |
| `crates/composition-core` | Graph model, validation, JSON adapter, prepared render settings, CPU pixel evaluator |
| `crates/composition-engine` | Independent region evaluation, per-stripe workers, cancellation, synchronous headless renderer |
| `crates/compositor-core` | Compatibility re-export of `composition-core` |
| `crates/composecraft-render` | Compatibility re-export of `composition-engine` |
| `crates/composecraft-core` | Existing compatibility re-export of `compositor-core` |
| `crates/composecraft-automation` | Unified command registry, project state, image sequence I/O, full-frame OFX fallback, render queue |
| `apps/composecraft` | ComposeCraft GUI, Python host, CLI, viewer, graph editing and live diagnostics |

These are Cargo crates in the current Natron repository, not yet independent Git repositories or dynamic libraries. The historical `composecraft.exe`, `composecraft-cli.exe` and `nr.exe` filenames and PhotoCraft integration protocol remain unchanged. Project UI only changes branding.

## Computation contract

`composition-core::JsonGraphAdapter` reads a script containing `graph`, `render` and optional `ui`. The graph retains serialized node operations, links and parameters. `render` contains the selected output ID, width, height, frame, sequence range, FPS, stripe height and worker count. There is no separate dimensions/output parameter to the new `RenderEngine::submit` entrypoint.

A `PreparedGraph` holds this validated, normalized information. An input adapter creates it; the execution engine neither parses JSON nor opens files. `ui` contains editor layout and connector positions and survives serialization, but its values never influence pixel output.

An existing saved ComposeCraft/Natron project with `settings`, `graph`, and `ui` is accepted by the JSON adapter. This initial adapter selects a Viewer if present, otherwise an Output/Write node. The converted script is independent of the legacy envelope; the legacy project-save format is not changed. A raw graph without `render` or legacy `settings` is rejected rather than inventing render settings.

Source pixels come through `RegionSource` supplied by the host. For the normal Viewer and queued Write path, `composecraft-automation` resolves/caches Read images and supplies them to the common engine. Graphs containing reachable enabled OpenFX nodes still use the existing full-frame callback: the common scanline renderer refuses OFX nodes until their ROI/render-window adapter exists. External resource loading and filesystem authorization remain host responsibilities.

The old `RenderEngine::start(graph, output, options, source)` remains available for compatibility clients. New code should use `RenderEngine::submit(prepared, source)` and `render_prepared(prepared, source)`; never add new render semantics only to the old interface.

## Useful commands for Windows

Build the core without the GUI, Python or OFX dependencies:

```cmd
scripts\build\build.cmd core-check
scripts\build\build.cmd core-test
```

Run the headless core example without the application:

```cmd
cargo run -p composition-engine --example scanlines
```

Once `composecraft-cli.exe` has been built:

```cmd
target\debug\composecraft-cli.exe compose-check examples\basic-composition.json
target\debug\composecraft-cli.exe compose-render examples\basic-composition.json result.rgba32f
```

The example is 64 × 48 pixels. `result.rgba32f` is headerless row-major, little-endian, linear *premultiplied* RGBA32F (64 × 48 × 16 bytes). The prototype CLI renderer accepts only embedded pixel-local graphs, not external Read/ImageInput sources. Full file I/O and sequences are currently served by the existing application adapter.

After core tests pass, run the normal workspace `check`, `test` and GUI build. No automatic `cargo clean` or `rebuild` is necessary.

## Known constraints and follow-on work

- Render-time parameters are packaged with the graph, but temporal node evaluation and time-sampled parameters are not yet implemented in the core renderer. The `frame` and FPS are validated and available to future nodes.
- Current row-strip execution is valid for pixel-local operations. Spatial/temporal ROI contracts, full-frame fallback planning and OFX tile rendering are pending.
- The Viewer still presents finished frames for the standalone application. True progressive repaint from every stripe needs its own GUI work; the PhotoCraft editing bridge already accepts streaming stripe events.
- Frame caches are not persistent across all renders. Existing Read image decoding cache remains in `composecraft-automation`.
- A future USD-inspired graph adapter may implement layer composition, references, namespaces and opinion strength. No USD library is linked and no USD support is claimed.
- PhotoCraft, AniCraft and VectorCraft adapters will be ported only after the new core becomes stable.

## Acceptance tests

1. `composition-core` JSON roundtrips preserve graph links, UI layout, and render settings.
2. Invalid output IDs and dimensions fail before evaluation.
3. `composition-engine` produces the same pixels as the old full-frame evaluator for pixel-local nodes.
4. Multiple stripes are emitted with exact y/row bounds; cancellation rejects stale generations.
5. Normal ComposeCraft projects continue to open/save and old IPC sessions connect without a protocol change.
6. The GUI title displays ComposeCraft and revision `CC-CORE-SPLIT-R01`.
