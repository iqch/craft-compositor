# Craft Compositor — current architecture and revisions R56–R64

**Scope:** Craft Compositor is an independent Rust library workspace. ComposeCraft and AniCraft use its reusable crates. Beginning with **R64**, `craft-compositor-cli` is an additional, independent client *inside the Craft Compositor repository*, with its own binary `craft-compositor_cli.exe`. No HTTP server, process lifetime management or CLI argument parsing is part of `composecraft-runtime` or `composition-engine`.

## Components

| Component | Responsibility |
| --- | --- |
| `composition-core` | Graph/NodeOp model, script, raster and parameter types. |
| `composition-node-api` | Typed packet/channel contracts, ROI, dirty/provenance metadata, kernel interfaces. |
| `composition-engine` | Pull evaluator, full-packet and ROI caches, temporal history, scheduling, per-node counters. |
| `composition-node-*` | Computational node kernels. |
| `composition-io-files` | File reader/writer implementations and path/sequence resolution. |
| `composecraft-runtime` | Shared embedded/standalone rendering and project I/O API. **No HTTP or CLI.** |
| `craft-compositor-cli` | Independent command-line and HTTP client, built as `craft-compositor_cli.exe`. |
| ComposeCraft (separate repository) | Graph editor, UI, diagnostics overlay, independent GUI and CLI-distribution targets. |
| AniCraft (separate repository) | Stage/document/FX consumer; no dependency on the CLI client. |

## Recent behavior changes

- **R56:** DataFilter, DataMerge, Point, particle packet preservation and Particle Render fallback sizing; named non-raster data moves with raster when appropriate.
- **R57–R59:** temporal Push/Pull packet transport and missing-history reconstruction, including chronological replay; avoid substituting incompatible raster sizes for fallback.
- **R60:** repeated-ROI feedback performance: full-frame temporal packet reuse, Pull cache independent of Push's short history limit, branch hash outside the per-request hot path, and parallel independent raster ROI work.
- **R61:** `dirty` means current node's changed channel names; `ChannelOrigin` and `ChannelModification` track creation and last change; immutable `Arc`-based payloads pass through without pixel-buffer copying; per-node execution/time/cache-hit diagnostics; default `Write.renderable=false`.
- **R62:** data-only PolyCurve passes all incoming named channels without synthesizing raster; connected-raster PolyCurve continues to composite. Output contracts and raster regression fixtures updated.
- **R63:** tests requesting data-only packets use `request_frame` instead of raster-only `request_native_frame`; no behavior change to computational kernels.
- **R64:** CLI moved into a separate Cargo client, with `--render`/`--server`, a configurable HTTP endpoint, per-node JSON override, Writer selection and stats. The shared runtime retains only its original rendering responsibilities.

## Current documentation

- [CLI, HTTP and overrides](cli.md)
- [Packet channel provenance, dirty and zero-copy semantics](packet-channels.md)
- [Node execution and cache diagnostics](node-diagnostics.md)
- [Particle and temporal feedback](particles.md)
- [Consumer integration and Git/lockfile updates](consumer-integration.md)
- [Progress and design history](progress/2026-12-09-r64-standalone-cli.md)

## Verification and build discipline

The Craft Compositor build/tests should pass **before publishing** a new engine commit and triggering expensive consumer application rebuilds. Standard commands from the core repo are `cargo test --workspace --jobs 8` and `cargo build --release --workspace --jobs 8`. The independent CLI can be built alone with `cargo build --release -p craft-compositor-cli --bin craft-compositor_cli`. The normal workspace build includes it. The core's local build script may also stage/commit/push depending on its mode; use `scripts\build\build.cmd local` to avoid publishing before verification.

`composecraft-runtime::SOURCE_REVISION` is the live runtime label. The `composition-core::SOURCE_REVISION` constant is a frozen compatibility marker and should not be changed just to advance the root `REVISION`; doing so can unnecessarily rebuild many downstream crates. Cargo Git dependency source revision changes can still cause application recompilation even for documentation-only changes. **Documentation-only updates do not require changing `REVISION`.**

The historical `docs/progress/` records include earlier design stages and old workspace names; their build-status statements apply to their own time. Consult these current pages for the R64 architecture and contracts. All documented code behavior is grounded in source review; a successful Windows build of R64 is not asserted here.
