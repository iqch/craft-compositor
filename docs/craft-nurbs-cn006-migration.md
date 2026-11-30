# CORE-R23: Craft NURBS host-independent API — rolling main integration

## Dependency policy

The Craft Compositor host uses the `craft-nurbs` **main branch** from `https://github.com/iqch/craft-nurbs.git`. The manifest contains **neither a Cargo package version constraint nor a Git revision pin**:

```toml
craft-nurbs = { git = "https://github.com/iqch/craft-nurbs.git", branch = "main" }
```

A Git branch in `Cargo.toml` does **not** automatically override the Git revision already selected by `Cargo.lock`. Execute `scripts/build/adopt-cn006.ps1` to refresh the lockfile from the current published HEAD of `main`. The script first asks `git ls-remote` for HEAD, then runs `cargo update --package craft-nurbs --precise <observed SHA>` and verifies that all `craft-nurbs*` packages in `Cargo.lock` resolve to that SHA. It does not write a `rev` or `version` to the manifest. Re-run this script whenever you want the newest published code. The lockfile is kept so subsequent `--locked` builds are reproducible between refreshes.

## Scope

CN.006 renames extracted internal geometry/color/pathops identities to `craft-nurbs-geom`, `craft-nurbs-color`, `craft-nurbs-pathops`. The public `craft_nurbs::{geom,color,pathops,nurbs}` interface used by the supplied `cc.11.zip` was retained. The host-side editable curve graph, prepared curve cache, ROI scheduler, and Region/SDF adapters remain in the compositor. Per-request `threads: 1` preserves host-owned scheduler behavior. Craft NURBS CPU rasterization outputs premultiplied display-sRGB RGBA8; the compositor must keep its conversion to linear premultiplied RGBA32F. No document, graph, packet or timeline contract changes are requested.

## Apply and validate

1. Unpack `craft-compositor-CORE-R23-*.zip` into the Craft Compositor repo root, replacing its `Cargo.toml`, `README.md`, runtime revision marker, and the earlier migration script if present. Do not delete or replace `Cargo.lock`.
2. Run `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build\adopt-cn006.ps1`. Pass `-Release` only if you want the release build after tests. This will query the **latest published main at execution time**.
3. The script backs up existing manifest and lock in `scripts/build/reports`, refreshes only `craft-nurbs`, validates resolved sources, runs all-target checks/tests, doctests, and a duplicate dependency tree. It logs any other lockfile changes; review those before accepting the update. On failure, backups remain and no rollback is attempted.
4. Send `scripts/build/reports/result-cn006-adoption-*.zip` for review. Validate warnings, ROI/alpha, ICC/CMS context, NURBS weights, caps, closed curves, Region/SDF and reopened graphs before considering migration complete.

**Safety:** The script never commits, pushes, checks out branches, resets, cleans or deletes target. Avoid default `scripts/build/build.cmd` until the change is reviewed: its normal mode may commit/push. Use `build.cmd local` only after the update if you require a standalone no-publish build.

The latest `main` is an **integration target**, not proof that its API is backward-compatible. A future upstream change may require compositor adaptations; failed validation must be fixed before adoption.

## Validation status

Prepared from a static review of `cc.11.zip` and the Craft NURBS CN.006 contract. Cargo, PowerShell and full Rust tests were unavailable in the authoring environment. No compiled or runtime compatibility is asserted.
