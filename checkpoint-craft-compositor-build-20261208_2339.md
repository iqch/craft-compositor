# Craft Compositor R55 — cumulative source + build verification

Date: 2026-12-08T23:39:45+02:00

- Cumulative source replacement over R51 or R52–R54, including particle source, renderer size tests and revision synchronization.
- Revision label is `CRAFT-COMPOSITOR-R55` in both root and runtime. No `CORE` component.
- `composition-core::SOURCE_REVISION` reads root REVISION at compile time.
- Includes independent `scripts/build/verify-r55.ps1`: resolves project root, checks revision consistency, runs Cargo check, test (all targets), and release build, writes log, does not commit/push.
- Does not overwrite the user's local `scripts/build/build.cmd` / publication pipeline. That script's `Cannot determine SOURCE_REVISION for the commit` failure cannot be repaired reliably without its source; publishing with it is not verified.
- Only source/static checks were possible here. Cargo/rustc unavailable, so Rust build is **not verified**.
