# CORE-R16 — Craft Patterns field adapter (source candidate)

**Scope:** Craft Compositor only; no source code copied from `craft-patterns`.

## External dependency

`craft-patterns = { git = "https://github.com/iqch/craft-patterns.git", branch = "main" }`

The dependency is declared at the workspace root and used from `composition-core` and `composition-node-basic`. No local `path`, fixed `rev`, tag or vendored pattern source is permitted. `Cargo.lock` must be regenerated against the actual published GitHub `main` commit with Cargo before this candidate can be considered an integrated build.

## New Node Graph operations

- `pattern`: configurable scalar field generator. `PatternSettings` chooses an upstream `Pattern::ALL` name, seed, frequency, octaves, lacunarity, gain, `pixel_scale`, optional two-axis period, floating frame-coordinate `time`, output width and height. Output: linear grayscale `R=G=B=scalar`, `A=1`. Connect it to a Grade/ColorCorrect Mask input to use luminance directly.
- `vector_field`: same field parameters with three modes (`independent`, `gradient`, `curl`), provided by the `craft-patterns` crate. Output uses existing RGBA float32 Raster transport: `R=X`, `G=Y`, `B=0`, `A=1`, with signed components in `[-1,1]`. Do not remap to `[0,1]` or collapse to grayscale before displacement.
- `displace`: two raster inputs, `Source` and `Vector Field`; independent signed X/Y displacement amplitudes; edge handling via existing border modes and existing interpolation choices. A disconnected field is neutral/pass-through. Source ROI requests expand by a bounded displacement radius and preserve absolute coordinates.

The producers themselves are pure field sources; they do not read or warp images. The displacement consumer is a separate node.

## Context and ROI

- New Pattern and Vector Field nodes are created with a `$time` binding and accept fractional `Context.time` values as **frames**, never seconds or values divided by FPS.
- Both pattern sampling and displacement use absolute image coordinates. Tile origins never reset the pattern.
- The runtime's source-size adapter and the core node registry recognize the new variants.
- Subframe `time` reaches kernels through resolved node parameters from `ContextNode`; `RenderRequest.frame` remains an integer and is not reinterpreted as time in seconds.

## Boundaries

- The host still has no standalone `Warp` node in the supplied snapshot. The new `vector_field` output is an ordinary signed-channel raster and can be consumed by future Warp/effect nodes without introducing a second packet type. `displace` is implemented as a first consumer.
- The library-specific mathematical implementation, Material/PBR editors and graphical node menu of ComposeCraft are outside this project.
- This is a source candidate pending confirmation that Craft Patterns has been published to GitHub `main` and real Cargo validation. See the accompanying verification report.
