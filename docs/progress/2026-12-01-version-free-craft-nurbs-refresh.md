# CORE-R26.1 — Always refresh Craft NURBS from GitHub main

The workspace `Cargo.toml` already has the version-free dependency:

```toml
craft-nurbs = { git = "https://github.com/iqch/craft-nurbs.git", branch = "main" }
```

The branch declaration by itself **does not** refresh the Git commit recorded in `Cargo.lock`. The local Craft Compositor build wrappers are deliberately untracked and were not present in the delivered `cc.11.zip`, so this delta does **not** replace them with an invented build pipeline.

## Apply once

Extract this delta into `C:\Users\papoi\Documents\GitHub\craft-compositor`, then run:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build\install-craft-nurbs-refresh.ps1
```

The installer inserts a guarded pre-build call into existing `scripts\build\build.cmd` and, when present, `check.cmd`. Exact prior contents are backed up in `scripts\build\backups`. Running the installer again is harmless.

Subsequently, use the **unchanged** build commands: `scripts\build\check.cmd` or `scripts\build\build.cmd`. Each invocation queries remote `main`, then updates only `craft-nurbs` via `cargo update --package craft-nurbs --precise <remote SHA>`, when necessary. It validates that all Craft NURBS Git source entries in the lockfile point at the requested commit. No hardcoded semver, tag, or revision is used in the manifest.

Update errors stop the wrapper before its normal Cargo stages, so the existing publication stage cannot run against an old dependency. Existing Git commit/push behavior **after a successful build** remains unchanged. The helper does not run commit, push, clean, or delete build artifacts. `clean` and help modes bypass the preflight.

This assumes a standard `@echo off` CMD launcher. A wrapper with a different structure is rejected without modifications. Native CMD/PowerShell/Cargo execution and actual compatibility with CN.007 still require the owner's Windows checks. Changes in upstream can introduce new compile errors; this updater does not override them.
