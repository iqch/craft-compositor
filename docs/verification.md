# Craft Compositor — validation, release and consumer handoff

**Documented feature baseline:** CORE-R70; **documentation metadata:** CORE-R72; **date:** 2026-12-10. This is an acceptance checklist, not an assertion that the complete R70/R71 source has been run or published.

## Verified evidence versus outstanding work

- **CORE-R67:** the user's Windows log at 2026-12-10 00:31 showed `cargo check` succeeded, but a new particle-raster test requested ROI 8×2 outside its incorrectly configured 3×2 test canvas. R68 corrected that test fixture.
- **CORE-R68:** the user's Windows build log at 2026-12-10 00:43 showed workspace check and **all workspace tests passed**, including the previously failing particle ROI test. The release build then failed trying to replace `target\release\craft-compositor_cli.exe` with Windows `Access is denied (os error 5)`, consistent with a running or otherwise locked executable. This is **not evidence of a compile failure**; it is also **not a successful release build**.
- **CORE-R69:** explicit server script-reload semantics were authored, but a successful Windows run of that change has **not** been established in the supplied evidence.
- **CORE-R70:** the user's Windows log (2026-12-10 02:59) confirms `cargo check --workspace --all-targets` succeeded. Workspace tests stopped with one failure: `memory_writer_matches_file_pixels_without_creating_an_output_path`. The test kept its output directory from the previous disk-mode format iteration and then wrongly attributed that directory to MemoryExport. Of 51 `composecraft-runtime` tests, 50 passed and 1 failed; later packages and release build were not reached. This is a faulty test fixture, not evidence of a memory render disk-write defect.
- **CORE-R71:** documentation and revision label only; no new render algorithms.
- **CORE-R72:** fixes the test fixture by using an isolated output directory for each image format (PNG/JPEG/TIFF) and cleaning up after each disk-mode comparison. No engine behavior changes. `cargo test` and the release build for R72 are **not yet verified** in Windows.

## Run before publication

From the **Craft Compositor** repository on Windows, quit any running CLI/server first:

```powershell
Get-Process -Name 'craft-compositor_cli' -ErrorAction SilentlyContinue
# Stop it only after confirming this is the server you intend to shut down.
cargo check --workspace --all-targets --jobs 8
cargo test --workspace --jobs 8
cargo build --workspace --release --jobs 8
```

The default local `scripts\build\build.cmd` may stage, commit, and push. For validation **without** automatic publication use `scripts\build\build.cmd local` (if that local script exists) or the Cargo commands above. Do not `cargo clean` just to change the revision label. Confirm the binary was replaced successfully and matches the active source revision.

## CLI smoke tests

1. Start `craft-compositor_cli.exe --server --script <your-saved-project.json> --bind 127.0.0.1:9000 --endpoint /render`; open `http://127.0.0.1:9000/render`. The `--bind` port and browser port must match.
2. With at least one `Write.renderable=true`, render two different frames. Confirm `results[*].storage == "memory"`, preview/download routes return encoded bytes, and **no file/directory from Write.filename is created**. Verify PNG and at least one non-browser format such as TIFF. Where there is no active Writer but a connected Viewer, verify in-memory preview fallback.
3. Modify the saved JSON while the server is running. Render again: settings and graph must **not change**. Call `POST /render/reload`: successful replacement must update settings and invalidate previous image routes. Malformed replacement must preserve the previously loaded working graph and previous previews.
4. Supply a per-request override; it must affect only that render and must not rewrite the saved JSON. Confirm `--stats PATH`, if used, writes JSON **explicitly**, even though images are in memory.
5. Stop the server. Run `--render` with an enabled renderable Writer; this separate mode must **create a disk image** and return structured statistics.
6. Check memory use for repeated large frames and multiple Writers; the current server keeps the latest image set in memory, has no persistent cross-request render cache and serves requests sequentially. Do not expose its unauthenticated listener on public interfaces.

## Engine/consumer acceptance

- Compare raster pixels, dimensions, ROI/crop, alpha, filename sequence and supported format encode for `DiskExport` versus `MemoryExport` (including partial last stripe and no-frame cases).
- Confirm a Writer rendering many bands performs Particle Render as needed per band while particle-only Emit/Simulate state is shared across ROI requests; a raster-bearing packet must remain ROI-correct.
- Confirm Push/Pull missing-history results do not invent raster/particle channels; test a cold replay and forced fallback.
- Review diagnostics (`executions`, `cache_hits`, inclusive time) across different Writers/executors, and compare Viewer results after playback stops in the **ComposeCraft** application. The GUI Diagnostics dock is a separate consumer feature, not part of this engine binary.
- After validated publication in `main`, update the exact Cargo Git dependency in ComposeCraft and AniCraft as appropriate, review Cargo.lock changes and build both consumers. Existing binaries do not automatically update from changes to dependency source.

## Known limitations

The HTTP server has no authentication or TLS, is sequential, holds only the latest virtual image set, and does not promise persistent packet caches across requests. The returned memory frame is **encoded image bytes**, not raw RGBA32F; raw packets remain the route for float/channel access. Older documents in `docs/` may describe unimplemented transport/socket designs; those are not deliverables of CORE-R70.
