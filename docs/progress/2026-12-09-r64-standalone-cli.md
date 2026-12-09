# Craft Compositor R64 — independent CLI client

The `craft-compositor-cli` package is an independent workspace member. Its executable target is named `craft-compositor_cli` and builds by default with `cargo build --release --workspace`. To build just the client: `cargo build --release -p craft-compositor-cli --bin craft-compositor_cli`.

The source lives in `crates/craft-compositor-cli/src/lib.rs` and `src/main.rs`. The library packages `composecraft-runtime`, `composition-engine` and other core crates neither import nor depend on this client. The runtime does not own HTTP, TCP listeners, command-line arguments or browser pages. The small public `main_entry()` facade exists only in the CLI client package so that independent distribution packages can reuse exactly the same client implementation.

Usage:

```powershell
cargo build --release --workspace
.\target\release\craft-compositor_cli.exe --render --script shot.json --frame 12 --stats stats.json --override '{"Writer":{"renderable":true,"filename":"D:/renders/shot.png"}}'
.\target\release\craft-compositor_cli.exe --server --script shot.json --bind 127.0.0.1:8765 --endpoint /render
```

In `--render` mode only `Write` nodes with `renderable=true` run; HTTP also allows a connected Viewer preview when no Writer is enabled. `--override` accepts a JSON object keyed by exact node name. Node statistics are produced by the existing `PacketExecutor` diagnostics.

The new client is not pulled into ordinary builds of dependent applications merely because they depend on `composecraft-runtime`. It is a separate package. Cargo/rustc could not be executed in this authoring environment; build and Windows runtime verification are pending.
