> **R64 current integration note:** the shared Rust crates are GUI-independent and do not contain CLI/HTTP-server code. Craft Compositor now also contains a **separate** `craft-compositor-cli` Cargo client producing `craft-compositor_cli.exe` during an ordinary core workspace build. ComposeCraft CC-R137 has an independent *distribution* crate to build the same client beside `composecraft.exe` in its workspace, without the GUI invoking it. AniCraft remains a library-only consumer. A Cargo dependency on `composecraft-runtime` does not automatically build a dependency's binaries. Publish and test Craft Compositor first, then resolve the new Git commit in each consumer's `Cargo.lock`; neither copying files nor replacing the library source changes an already compiled executable. See [current architecture](current-architecture.md) and [CLI](cli.md).

## Current integration procedure (CORE-R70)

For routine updates, validate Craft Compositor first, then publish a verified commit and update the dependent Git source in each consumer's `Cargo.lock` (ComposeCraft, AniCraft as applicable). Recompile the consumer; a Git update alone does not replace its EXE. The independent `craft-compositor-cli` crate and its HTTP listener are **not** loaded by `composecraft-runtime`. ComposeCraft may arrange to distribute a copy of the CLI binary beside its GUI as a separate workspace target. For current API behavior and validation see [architecture](current-architecture.md), [memory-write](memory-write.md), [CLI](cli.md), and [release checklist](verification.md).

All original extraction/pruning steps below are historical and should **not** be rerun on an already migrated consumer repository.

# CORE-R19 — Context handoff

See [execution context](execution-context.md). The embedded host can construct a `ContextNode` from an integer scene frame, an explicit floating-point scene time, and a JSON object, then pass it to `render_with_metadata_and_context`. Keep the existing integer render frame argument unchanged for Reader, animation and OFX. Do not write per-render values back into the saved graph. The ComposeCraft editor and AniCraft FX UI require separate host patches after core validation.

# Shared parallel rendering — approved follow-up (2026-11-27)

See [parallel ROI rendering](parallel-rendering.md). CORE-R18 is the implemented scheduler source baseline for the CORE-R19 Context foundation. Consumers must use the shared library scheduler and a bounded process-wide CPU budget; no per-layer or per-Viewer pools. Preserve existing synchronous APIs, graph/packet contracts and permissions, and use immutable frame/document snapshots. ComposeCraft owns progressive GUI consumption and settings; AniCraft owns stale-frame rejection and host lifecycle. Validate the core before binding both consumers to the same verified published commit. The historical migration steps below describe the original extraction; they are not instructions to re-extract the library.

# Consumer migration and updates

Initial local layout: `GitHub/craft-compositor`, `GitHub/composecraft`, `GitHub/anicraft` as siblings. Extract CORE-R01 in the first directory and the host patches in their corresponding roots. The host manifests reference the sibling engine through workspace dependencies. No host links to the other host's crates.

Run `cargo check --workspace --all-targets` and `cargo test --workspace` in the engine first. Then build both apps. After checking that the extracted engine is complete, run the provided `scripts/prune-extracted-engine.py` from any directory, with `--composecraft <path>`; first use dry-run (default), then `--apply`. This checks all old engine files against the R12.46 baseline before deleting anything. Unknown or modified files stop cleanup; review and migrate local changes manually. The old directories are already excluded from the app workspace.

Create the new Git repository and commit/push the engine yourself. Then execute `python scripts/bind-consumers.py --composecraft ../composecraft --anicraft ../anicraft --git-url <actual repository URL> --rev <full commit SHA>` from the engine directory. The script updates both hosts' workspace dependencies to the exact same Git source and revision, and adds only that source and craft-nurbs to the existing AniCraft source allowlist. It makes no commits, does not contact GitHub and does not edit either lockfile. Build both hosts without `--locked` once; review and commit the resulting Cargo.lock files. Run `cargo deny check licenses bans sources` in AniCraft; dependency licenses still require verification.

For subsequent engine changes: edit/test only this repository, publish a new commit, then run the same binding command with its new SHA and rebuild both hosts. No rendering source in either consumer needs changing unless the public API changes. Each executable links the Rust library statically: replacing the source or updating a lockfile alone does not update an already built binary. This is not a runtime DLL.

The initial app revisions are CC R12.47 and AC-FX-R18. The engine has its own revision label (`composecraft_runtime::SOURCE_REVISION`) for diagnostics. Standalone Viewer/Writer orchestration now lives in `composecraft-runtime::io_pipeline`; the controller reexports `ProjectSettings` and forwards to that library. Algorithms and file/OFX behavior are preserved from R12.46, not rewritten.

## Merge mixed raster/geometry output (R15)

Merge combines raster pixels when raster inputs exist and preserves
`curves` (`Curves`) and `native.curves` (`NativeCurves`) from both inputs
in merge order. Source packets containing one `curve` are promoted to
the multi-curve channel. Curve-only inputs are valid: evaluation
returns geometry channels without synthesizing a raster buffer.
The consumer must not infer that a raster channel exists merely from
the node's static output description; always inspect the packet.
The mix control at zero suppresses the foreground's geometry, just
as it suppresses its raster contribution. Native CurveFile data stay
authored; rasterization remains a separate consumer operation.
