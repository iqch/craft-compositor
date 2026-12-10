# Craft Compositor — current architecture (CORE-R70 source, R71 documentation)

**Scope and status (2026-12-10).** Craft Compositor is a Rust workspace containing the reusable, GUI-independent renderer **plus** an independent CLI/HTTP client. Its current source baseline includes rendering changes through **CORE-R70**. **CORE-R71 updates documentation and the revision label only.** Rust/Windows validation is known to have passed for CORE-R68 workspace tests; new R69/R70 changes still require a complete local build and behavior check. See [verification and release checklist](verification.md) rather than inferring release quality from the revision number.

## Repository boundaries

| Package / consumer | Current responsibility |
| --- | --- |
| `composition-core` | Serialized graph and `NodeOp` definitions, render settings, geometry, raster and parameter types. |
| `composition-node-api` | Typed `Packet`, named channels, `Arc`-backed payloads, ROI contracts, creation/change provenance, `ExternalSource`/`ExternalSink`. |
| `composition-engine` | `PacketExecutor`, pull evaluation, prepared graph, ROI scheduling, packet caches, invalidation, temporal Push/Pull history, opt-in diagnostics and execution contexts. |
| `composition-node-*` and `composition-node-registry` | Kernels for drawing, patterns, geometry, particles, image processing, and OFX dispatch. |
| `composition-io-files` | Image readers and file sinks; `MemorySink` collects **encoded** Writer images without disk output. |
| `composecraft-ofx` | Native OpenFX hosting and compatibility, not a browser/server. |
| `composecraft-runtime` | Host-facing `io_pipeline` for standalone/embedded rendering, Writer disk and memory entry points; no CLI flags or HTTP listener. |
| `craft-compositor-cli` | **Separate** executable client (`craft-compositor_cli.exe`) for one-shot disk render and sequential HTTP in-memory render. |
| ComposeCraft (different repository) | User interface, node graph, Viewer, CLI redistribution, and UI diagnostics; updates core via Cargo Git dependency. |
| AniCraft (different repository) | Stage/document/FX consumer of shared libraries, not of the CLI HTTP server. |

The CLI Cargo **package** is named `craft-compositor-cli`, while the **binary** is `craft-compositor_cli` (Windows: `.exe`). The reusable engine never starts this HTTP server as a side effect of embedding it.

## Data and execution model

- Graph edges carry typed packets, not just pixels. A packet can contain a raster, `RasterInfo`, native/authored curves, splines, points, matrices, particle systems, other named channels, and provenance metadata. Unchanged large payloads use `Arc` identity; modifying pixels allocates a new channel's data. See [packet channels](packet-channels.md).
- Rendering is ROI-aware. Write commonly requests multiple raster stripes; these are **not** necessarily full-frame executions of upstream data nodes. CORE-R65 handles full-canvas feedback cases, and CORE-R67 shares frame-global particle state across ROI requests **where no raster is carried**. Raster-carrying particle packets retain ROI-sensitive behavior. See [particles](particles.md) and [diagnostics](node-diagnostics.md).
- Push/Pull preserve complete temporal packets. A missing fallback can legitimately yield **no raster and no particle channel**; no imaginary transparent image is allocated. Cold-history reads can replay producer frames. These semantics must not be defeated by clients assuming every packet contains pixels.
- Node diagnostics are optional in the executor: `executions`, `cache_hits` and cumulative **inclusive** elapsed time. Inclusive timings of parent/child nodes overlap and should not be summed as if independent CPU time. The ComposeCraft UI has its own diagnostic enablement and display lifetime.
- Execution contexts distinguish `Preview`, `DiskExport`, and `MemoryExport`. Only a disk export can create a Writer output file; memory export returns an encoded image buffer. The user-visible Write node and graph JSON schema do **not** gain a special memory flag. See [memory-write](memory-write.md).

## CLI lifecycle and outputs (CORE-R64–R70)

- `--render`: load the saved JSON once, render active `Write` nodes with `renderable=true` (default false), and export image **files** through `DiskExport`.
- `--server`: load saved JSON **once at startup** and reuse the validated in-memory graph across render requests. Each render clones it for request-local parameter overrides; changes to the source JSON do not trigger reload. `POST <endpoint>/reload` explicitly reads/revalidates the script and replaces the active version only on success.
- HTTP rendering uses the same Writer sizing/ROI/encoding through `MemoryExport`, never the Writer's disk path. The latest rendered output set is kept in server memory and served by indexed preview/download endpoints; a successful later render replaces the previous set. A connected Viewer can supply a temporary in-memory preview when no renderable Writer is available. A separate `--stats PATH` request **does** write JSON to disk.
- The HTTP listener address (and **port**) is configured by `--bind HOST:PORT`, default `127.0.0.1:8765`. `--endpoint /PATH` controls the URL path, **not** the TCP port. The server has no `--port` flag. For a complete start/stop example see [CLI guide](cli.md#server-port-and-url).
- Current HTTP service is sequential, local-use and unauthenticated, with no TLS, per-client virtual-file isolation, jobs API or persistent render cache across HTTP requests. Don't expose it on a network without an external security design.

## Recent revisions, summarized

| Revision | Current contract / reason |
| --- | --- |
| R56–R64 | Named packet channels and data nodes, temporal fallback/history, zero-copy provenance and per-node diagnostics; independent CLI introduced at R64. |
| R65 | Missing Push/Pull history is represented as missing data; forced fallback preserves actual primary history; eligible feedback branch rendered as one full ROI. |
| R66 | Embedded browser render console, timeline, output tabs, CSS customization and per-node statistics. |
| R67 | Frame-global caching of particle-only data and correct independent raster ROI evaluation. |
| R68 | Corrects a regression **test fixture** canvas size, without changing algorithms. Windows workspace tests passed after the fix; the release build was blocked by a locked CLI executable, not a Rust error. |
| R69 | Server holds parsed script until explicit Reload; request overrides do not mutate persistent graph. |
| R70 | `MemorySink` / `MemoryExport` and in-memory encoded Write outputs; HTTP preview and downloads require no temporary output file. |
| R71 | Documentation consolidation and updated revision label; no rendering behavior change. |

## Documentation map

Start with [documentation index](index.md), [Rust NodeOp inventory](implemented-nodes.md), [CLI and HTTP](cli.md), [internal Write-to-memory API](memory-write.md), [packet channels](packet-channels.md), [particle/feedback behavior](particles.md), [node diagnostics](node-diagnostics.md) and [consumer integration](consumer-integration.md). Older architecture proposals and `docs/progress/` files are **historical**, may name superseded modules or earlier builds, and do not override current source/API contracts.

## Build / publication

From the Craft Compositor repository: `cargo check --workspace --all-targets --jobs 8`, `cargo test --workspace --jobs 8`, and `cargo build --workspace --release --jobs 8`. The local `scripts\build\build.cmd` (when installed) may **commit and push**; `scripts\build\build.cmd local` is the non-publishing path. Quit any running `craft-compositor_cli.exe` before release build to avoid Windows file-lock errors. Verify R70 memory export on Windows **before** updating consumer lockfiles or claiming release success. More detail: [verification](verification.md).
