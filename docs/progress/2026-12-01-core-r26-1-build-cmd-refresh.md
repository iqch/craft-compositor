# CORE-R26.1 (corrected): version-independent Craft NURBS refresh in build.cmd

The supplied `scripts/build/build.cmd` is the owner's original wrapper (`build(2).cmd`) with a small, explicit call to `refresh-craft-nurbs.ps1` inserted immediately before the existing `build.ps1` handoff.

The helper resolves `https://github.com/iqch/craft-nurbs.git` `refs/heads/main` with `git ls-remote` on **every invocation**; it compares the resolved SHA to all matching Git source entries in `Cargo.lock`; and, when different, runs `cargo update --package craft-nurbs --precise <remote HEAD SHA>`. This command does not specify a crate version, a release tag or a fixed Git SHA. The helper verifies the SHA recorded in the lockfile before returning. If the network or update fails, the wrapper refuses to start the build and therefore does not proceed to the publication stage.

This updates the **Git source** to the latest observed commit on `main`, not an arbitrary package from crates.io. Transitive dependencies may change as required by that commit. Cargo compilation checks API compatibility.

## Installation

Extract the ZIP *over the repository root* `craft-compositor`. There is **no one-time installer**. `build.cmd` and `refresh-craft-nurbs.ps1` are full files in `scripts/build/`. Use your usual command:

```cmd
scripts\build\build.cmd
```

Or for a nonpublishing compilation check:

```cmd
scripts\build\build.cmd check
```

The direct `scripts/build/check.cmd` wrapper, if present, is not modified because its exact original contents were not provided. Use `build.cmd check` for guaranteed refreshing. Keep `Cargo.lock` committed when the existing release pipeline publishes successfully. No `cargo clean` is performed; the existing `build.ps1` behavior is preserved.

## Validation

Verified statically: exact user-provided wrapper preserved apart from one insertion; CRLF retained; update is ordered before `build.ps1` for all supported modes; failures terminate with exit code 1; no fixed version/tag/SHA in the helper; helper resolved from `%~dp0`. Windows PowerShell, Cargo and release pipeline execution not performed in the container.
