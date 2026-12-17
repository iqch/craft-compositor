**CRAFT-COMPOSITOR-CORE-R85 (2026-12-17)** Explicit Debris cutout defaults in CN.015 test fixtures and compiler warning cleanup. Build pending.

**CRAFT-COMPOSITOR-CORE-R84 source candidate (2026-12-13):** Solid declares project canvas dimensions during format discovery, preserving its raster contract through deferred transforms and raster FX. R83 diagnostics regression retained and extended. Cargo verification pending.

**CRAFT-COMPOSITOR-CORE-R83 source candidate (2026-12-13):** Diagnostics for deferred and materialized nodes, fused transforms, direct curve rendering, parameter bindings, scoped containers and consumer endpoints. Cargo verification pending.

**CRAFT-COMPOSITOR-CORE-R82 source candidate (2026-12-12):** PolyCurve coordinate/ROI fixes and GUI Timeline work range. Cargo verification pending.

**CRAFT-COMPOSITOR-CORE-R81 source candidate (2026-12-12):** Deferred output Crop metadata, Writer preservation, and corrected Pan regression expectations. Cargo verification pending.

**CRAFT-COMPOSITOR-CORE-R80 source candidate (2026-12-12):** First hybrid deferred coordinate renderer, projective 4Points, Solid and Gaussian Blur. Windows / Cargo verification pending. 

**CORE-R79 source candidate (2026-12-12):** Particle Modify samples a raster and updates particle attributes; mass influences force acceleration.

**CORE-R78 source candidate (2026-12-12):** Per-channel 3×3 spatial matrices in Packet, Transform and metadata-only Pan nodes; unchanged raster buffers and source coordinates.

# Craft Compositor — shared engine and independent CLI client

**Current feature baseline: CORE-R77 (adjustable velocity-stroke particle anchor and asymmetric end falloff, variable width with antialiasing; source candidate; 2026-12-11).** Craft Compositor is a GUI-independent Rust rendering library workspace **and** hosts its own separate command-line/HTTP client package, `craft-compositor-cli`. The CLI binary is `craft-compositor_cli.exe`; it is a peer client of the libraries, not a part of `composecraft-runtime` and not a service called by ComposeCraft or AniCraft.

- [Documentation index — current API versus historical plans](docs/index.md)
- [Current architecture and revisions R56–R72](docs/current-architecture.md)
- [Actual `NodeOp` operations in source](docs/implemented-nodes.md)
- [Standalone CLI: **how to set server port**, render, HTTP, explicit Reload and overrides](docs/cli.md)
- [Internal Write-to-memory API and virtual files](docs/memory-write.md)
- [Typed packets, provenance and zero-copy transport](docs/packet-channels.md)
- [Particle feedback, ROI and temporal caching](docs/particles.md)
- [Per-node timing and cache diagnostics](docs/node-diagnostics.md)
- [Build, verification status and release acceptance](docs/verification.md)
- [Consumer update procedure](docs/consumer-integration.md)

From the Craft Compositor repository:

```powershell
cargo test --workspace --jobs 8
cargo build --release --workspace --jobs 8
# target\release\craft-compositor_cli.exe is produced by the workspace build.
# To build only this client:
cargo build --release -p craft-compositor-cli --bin craft-compositor_cli --jobs 8
```

**Server quick start / port:**

```powershell
.\target\release\craft-compositor_cli.exe --server --script .\shot.json --bind 127.0.0.1:9000 --endpoint /render
# Open http://127.0.0.1:9000/render in your browser.
```

The **port is the number after the colon in `--bind HOST:PORT`**; default is `127.0.0.1:8765`. `--endpoint` changes the URL path, not the port. There is **no `--port` option** in the CORE-R70 CLI. See [server port and URL](docs/cli.md#server-port-and-url) for alternatives and troubleshooting.

**R69–R70:** The HTTP server holds the script JSON in memory and reloads it only via `POST /render/reload` or **Reload script**. Each server Write produces an encoded virtual file in memory; no output file or temporary preview is written. In contrast, one-shot `--render` continues to create disk files. The HTTP server has **no authentication/TLS** and holds only its latest rendered file set; keep it on loopback. See [CLI](docs/cli.md) and [memory Write](docs/memory-write.md).

**Verification status:** CORE-R68 workspace checks/tests passed on the user's Windows environment, but that build stopped because Windows denied replacing a locked CLI executable. CORE-R70 passed `cargo check` but its workspace tests failed on a faulty multi-format MemoryExport test fixture; R72 corrects that test. R69–R72 do not yet have a confirmed complete Windows release build in the supplied evidence. See [acceptance checklist](docs/verification.md).

**CLI behavior:** `--render` evaluates enabled `Write` nodes with `renderable=true` (default false); `--server` exposes configurable `--bind` and `--endpoint`, reports per-node diagnostics and supports a connected Viewer preview when no Writer qualifies. Use `--override '{"NodeName":{"parameter":value}}'` for in-memory parameter changes and `--stats PATH` for a JSON report. This client is standalone; dependent applications do not import its HTTP code. [Complete usage and security notes](docs/cli.md).

**CORE-R73:** A host-resolved named geometry point can carry six values (`[x,y,r,g,b,a]`) and becomes a typed `PointRgba` on ExternalSource. The first two components and plain `[x,y]` snapshots are unchanged; Particle Emit uses the new color directly. [Contract](docs/geometry-context.md) · [Progress](docs/progress/2026-12-10-r73-colored-geometry-points.md). Rust build/test pending.

**CORE-R74:** Particle Emit reads actual NURBS color directly from the pinned `craft-nurbs` evaluator at the birth parameter; NURBS control insertion uses the library's native color-preserving refinement. Circle linear falloff and Velocity Strokes power/peak controls are available (peak default 0.75). [Revision notes](docs/progress/2026-12-11-r74-nurbs-color-and-particle-falloff.md). Build/tests pending.

**CORE-R75:** Corrects the accidentally shortened root `REVISION` used in R74 and synchronizes `composecraft-runtime::SOURCE_REVISION` with the canonical `CRAFT-COMPOSITOR-CORE-R75` label. The Windows R74 log confirmed `cargo check` successful; tests stopped at `runtime_and_core_revision_match` (`CRAFT-COMPOSITOR-CORE-R74` vs `CORE-R74`). No rendering behavior changed. [Revision notes](docs/progress/2026-12-11-r75-revision-consistency.md). Cargo tests for R75 are pending.

**Rebuild policy:** advance root `REVISION` and `composecraft-runtime::SOURCE_REVISION` together (the runtime test enforces their equality), but do not advance the frozen `composition-core::SOURCE_REVISION` merely for labeling. Consumers need a new pinned Git commit only after the engine/tests are validated. The local default `scripts\build\build.cmd` may publish changes; use `local` for a non-publishing validation run. Historical sections below describe older revisions, not the current architecture.

---

## Historical release notes (retained; not the current API/verification status)

## R59 — Cold-history Pull replay (source candidate)

Pull no longer silently drops named non-raster channels when its requested previous frame was not evaluated. The executor first reads the Push cache; on a miss with a positive offset, it reconstructs producer frames chronologically from the project start or the nearest available cached frame. Full typed packets, including particles, curve, spline, Point and raster, remain unchanged by the temporal transport. An unavailable frame before the project start or a zero-offset feedback miss continues to use the safe fallback. See [R59 progress](docs/progress/2026-12-09-r59-cold-history-replay.md). Rust verification is pending.

## R56 — Packet-preserving particles, DataFilter/DataMerge/Point (candidate)

Particle Emit and Particle Simulate pass through all input packet channels including raster pixels and metadata; Particle Render uses the configured fallback dimensions when no raster is available. DataFilter inspects and removes selected channels, DataMerge combines multiple input packets with later inputs replacing matching name/type, and Point creates or updates named position+RGBA channels. See [R56 progress](docs/progress/2026-12-09-r56-packet-data-nodes.md). Rust/Cargo verification pending.

## CORE-R53 — Particle Render canvas regression fix

Restore project-canvas sizing for particle-only graphs with Apply to input enabled. Connected background rasters still supply their dimensions; Apply to input disabled retains the configured fallback canvas. Regression tests cover all three cases. Rust test validation pending.

## CORE-R52 — Particle Render source and fallback

See [R52 progress](docs/progress/2026-12-08-core-r52-particle-render-source.md).

## CORE-R51 — Particle feedback and Viewer ROI fix

Particle Emit/Simulate no longer relay sampled 1×1 raster pixels as full output. Geometry/particles retain their full data, while Particle Render creates a raster over the real requested ROI. This fixes Viewer errors with the feedback chain through Push/Pull and Transient Merge, without changing fallback initialization or the input graph. See [particle nodes](docs/particles.md). Full Cargo verification remains pending.

## CORE-R49 — particle emission colors and raster composition

Particle Emit now follows evaluated NURBS outlines instead of connecting control vertices with straight lines. It samples birth locations by arc length, computes the local normal, and initializes each particle color as source straight-linear RGBA × the emitter's Particle Color (including alpha). Curve control colors and sampled raster colors are both supported. The resulting color is *mutable particle state*, not a permanent link to the source. See [particle nodes](docs/particles.md).

Particle Render can composite over an input raster using the same blend operations as PolyCurve, with an optional second raster input; pure particle input still renders on transparency. Existing graphs acquire the second socket and default to Over. This is an uncompiled source candidate pending downstream Cargo validation.

**CORE-R48 particle packet API restoration (source candidate):** restore the complete `Particle`/`ParticleSystem`/`particles` channel API omitted from the R47 delivery path, and ensure missing Pull history returns generic fallback without manufacturing a ParticleSystem. The `fallback_frame` startup behavior is preserved. [Details](docs/progress/2026-12-08-core-r48-particle-api.md). Cargo check/test still required.

**CORE-R47 particle execution parity (source candidate):** repair missing `BasicKernel` particle dispatch in the published `main` source and recognize `ParticleRender` as a project-sized raster in the shared runtime Viewer. Includes real kernel execution and curve→emitter→render→Viewer regression tests. See [R47 checkpoint](docs/progress/2026-12-08-core-r47-particle-viewer.md). Full Rust build remains unverified.

**CORE-R46 registry build fix (source candidate):** R45 omitted registration for the three particle NodeOp variants; this revision restores their BasicKernel dispatch, adds a regression test, and synchronizes `composecraft-runtime::SOURCE_REVISION` with root `REVISION`. [Details](docs/progress/2026-12-08-core-r46-particle-registry.md). Not yet Cargo-validated.

**CORE-R45 particle data and nodes (source candidate):** [ParticleSystem, parallel emission/simulation/render, generic Push/Pull](docs/particles.md). This is not a compiled or published release.


**Named geometry Context (CORE-R43 source candidate):** [Point/Matrix channels and native NURBS contract](docs/geometry-context.md).

# CORE-R26 — Merge alpha, On Top и ChannelMath (candidate)

См. [контракт ChannelMath и Merge](docs/channel-math-and-merge-r26.md). Новая нода 3-input ChannelMath и операции Multiply/On Top требуют Cargo-проверки, публикации общей библиотеки и обновления потребителей.

# Craft Compositor

## CORE-R24 — textured colored curves and component bindings (candidate)

PolyCurve has a second `Raster` input, independent of `Source`. In colored-curve mode, its premultiplied linear RGBA texture is mapped along the native curve strip. Existing one-input graphs acquire an unconnected second socket at load time. Multi-component bindings accept positional comma-separated scalar references, single references to entire arrays, or a bare provider-node name. In node-only color bindings, channel parameters must use `red/green/blue/alpha` or `r/g/b/a`, and may mix those aliases. OFX RGB/RGBA parameter types use color channels even if their field names are opaque. No source dependencies or raster format contracts are changed. This candidate requires local Cargo validation before acceptance.


## CORE-R23 — Craft NURBS CN.006 adoption candidate

Follow the latest published `craft-nurbs` GitHub `main` without a package version or manifest SHA pin. Run `scripts/build/adopt-cn006.ps1` to refresh the lockfile to the current GitHub HEAD, then validate the workspace without commit/push. Re-run the script to refresh again. Keep the existing lockfile until the script updates it; applying this delta alone does not migrate it. Public graph/packet formats, NURBS and SDF node code, linear-premultiplied float semantics and ROI contracts are unchanged. See [CN.006 migration](docs/craft-nurbs-cn006-migration.md). This is an unverified migration candidate, not a release.

## CORE-R22 — frame-based context time

`Context.time` is the floating-point frame coordinate, not seconds. At integer frame 9 it is 9.0, independently of FPS. Explicit host subframes are preserved. Existing AnimCurve x values are not automatically converted.

## CORE-R21 — parameter bindings and AnimCurve

See [parameter bindings](docs/parameter-bindings.md). This release adds a serialized context dictionary, parameter providers, and parameter-only animation curves.

## CORE-R20 — serialize native OFX test fixtures

Native fixture tests share C globals for host and suite pointers. Route every fixture call through the existing process-wide OFX runtime mutex for the entire native fixture lifetime. Keep parallel Rust test execution, all fixture assertions, the CORE-R19 Context contract and production rendering unchanged.

## CORE-R19 — implicit execution Context (foundation)

See [execution context](docs/execution-context.md). Every prepared script exposes one virtual `Context` with integer `frame`, floating-point `time`, and arbitrary host-provided JSON fields. Runtime snapshots are isolated from serialized scripts and from concurrent executions. Kernels can read the Context through `UpstreamRequests`; generic parameter references, editor UI and the AniCraft host field are not implemented by this core delta.

## CORE-R18 — parallel ROI rendering

See [parallel ROI rendering](docs/parallel-rendering.md) for the shared scheduler, worker budgets, Writer progress/invalidation separation, Viewer and embedded FX integration, node capabilities, OFX/NURBS constraints and acceptance tests. The CORE-R18 source includes the scheduler implementation.

## CORE-R17 - test dependency correction

Declare the workspace `serde_json` dependency in `composition-engine` for tests only. Preserve the CORE-R16 SDF Meta graph serialization regression test. No rendering, public API or build pipeline changes.

## CORE-R16 — independent curve outputs and curve fields

See [curve field nodes and packet contracts](docs/curve-fields.md). PolyCurve has a separate geometry output; Region and SDF Meta are shared GUI-independent field nodes. The established automated build pipeline checks, tests, builds, commits and publishes.


Shared, GUI-independent Rust composition library extracted from ComposeCraft R12.46 (runtime R12.45) and used by ComposeCraft and AniCraft. Initial extraction: **CORE-R01**. License: MIT OR Apache-2.0; vendored OpenFX API headers retain their own license notices.

## Workspace

- `composition-core`: graph, script, raster formats, packet-related model, geometry and colors.
- `composition-node-api`: pull evaluation and packet contracts.
- `composition-engine`: native raster evaluation, scheduling, caching, dirty propagation and render execution.
- `composition-node-*`: node kernels and registry.
- `composition-io-files`: file sources/sinks.
- `composecraft-ofx`: native OpenFX host, including C sources and headers.
- `composecraft-runtime`: library entry points for embedded FX, branch rendering, and ordinary Viewer/Writer I/O.
- `craft-compositor-cli`: **independent binary client**, with `--render` and `--server`; never a dependency of the runtime.

The **shared library crates** contain no GUI, egui, Python, HTTP listeners, CLI argument parsing or application document/process orchestration; those concerns belong to independent client crates. ComposeCraft retains the controller, presets, UI and application/session integration; AniCraft retains its stage, document and editor integration. Both use this same engine. A separate `craft-compositor-cli` workspace client provides `craft-compositor_cli.exe`; its CLI/HTTP implementation is not linked into the shared runtime. Application-specific boundary names in the existing embedded compatibility adapter are preserved.

## Build and test

```cmd
scripts\build\build.cmd
```

Since CORE-R11, the default Windows build is a publishing pipeline: check all workspace targets, test the workspace (including doc tests), build release, stage all non-ignored changes outside `scripts/`, commit with the revision from `composecraft-runtime::SOURCE_REVISION`, and push `main` to `origin`. A failed step stops the pipeline and returns its nonzero exit code. The full console log is retained under `scripts\logs`. The publishing mode requires a checkout on `main` with `origin` pointing to the Craft Compositor repository. Review `.gitignore` and keep unrelated changes out of the working tree before running it. Ignored source files under crate `src` and ignored crate manifests are rejected rather than silently omitted or force-added. The entire `scripts/` directory is local and excluded from automatic Git staging, regardless of ignore rules. Staged additions and modifications under `scripts/` block publication. Explicitly staged removals of previously tracked scripts are preserved and committed, allowing `git rm --cached` cleanup without removing local files. Existing tracked scripts are not removed automatically. When there are no staged changes, the commit is skipped and any pending commits are still pushed. If push fails, the successful local commit remains available for a retry.

Use `scripts\build\build.cmd local` for check, tests, and release without Git staging, commit, or push. `scripts\build\check.cmd` remains a check/test-only command. The `debug`, `check`, and `test` build modes remain non-publishing. Windows PowerShell (5.1 or newer), Cargo, and Git (publishing mode) must be in PATH. No global dependency update is performed.

```powershell
cargo run -p composition-engine --example scanlines
```

Native OFX compilation requires a C compiler. `craft-nurbs` is fetched from its Git repository. The first Cargo invocation creates the workspace lockfile; the publishing pipeline stages it after verification (it must not be ignored). External OFX plugin installation is optional for synthetic fixtures and required for actual plugin tests. No binary plugins are included.

## Consumer integration

See [migration and updates](docs/consumer-integration.md). Keep crate and public Rust API names stable. The application lockfiles are independently resolved; both must select the same engine commit. The historical subsystem documents in `docs/` describe the implementation at extraction, and may contain old ComposeCraft workspace paths or superseded notes. The workspace boundary described here takes precedence.

## PolyCurve / Craft NURBS

CORE-R08 extends the [native PolyCurve contract](docs/polycurve-nurbs.md) with named incoming geometry, knot-preserving refinement, colored profiles, spline packets and Pan geometry. The delta includes CORE-R07 changes. Validate the core before advancing app dependencies.

CORE-R09 adds independent stroke caps for PolyCurve. See the sampling follow-up in [the PolyCurve contract](docs/polycurve-nurbs.md).

CORE-R10 adds CN.003 length-bounded colored stroke sampling and a bounded prepared geometry cache. The dependency follows the published `craft-nurbs` main branch; run the complete check/build before publishing and commit the resolved lockfile.

CORE-R11 automates the verified Windows check/test/build/commit/push pipeline; rendering APIs and algorithms are unchanged.

CORE-R12 stores build logs in the local `scripts/logs` directory and excludes local scripts from automatic publication. Rendering APIs and algorithms are unchanged.

CORE-R13 supplies the complete local build launcher, PowerShell pipeline and check wrapper together. The launcher and log announce the pipeline version to distinguish it from the legacy release-only script. Rendering APIs and algorithms are unchanged.

CORE-R14 corrects the adaptive sampling density test to inspect the nested `PreparedCurve.stroke` and permits explicitly staged removals of formerly tracked local scripts while still rejecting additions and modifications. No rendering algorithm changes.

CORE-R15 corrects the diagonal square cap regression fixture: the larger canvas leaves room for the conservative colored stroke crop, which must be non-full in this test. A full-canvas crop is represented by None. The pixel and ROI checks remain enabled for polygon, plain NURBS and colored NURBS. No rendering or pipeline changes.
