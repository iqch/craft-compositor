# CORE-R43 — Named geometry in the Context / ExternalSource boundary

The AniCraft host keeps authored name selectors in the per-FX Context and evaluates them into typed geometric data for the current frame. Craft-Compositor is host-neutral: it only consumes the resulting snapshot. It does not read `.anicraft` documents, resolve layers, or pin an application release. This source change targets current GitHub `main`, not a named release.

## Snapshot fields

```json
{
  "geometry:points": {"Hand": [45.0, 70.0], "Rig.Hand": [12.0, 34.0]},
  "geometry:frames": {"Hand": [[1, 0, 45], [0, 1, 70], [0, 0, 1]]},
  "geometry:curves": ["Body"]
}
```

`geometry:points` and `geometry:frames` can also be arrays of names when a graph is run without a host. A name-list-only snapshot yields zero Point / identity Matrix placeholders. Host-resolved values have 2 components for a plain Point, or **6 components `[x,y,r,g,b,a]`** for a colored point (`PointRgba`), and a row-major 3×3 homogeneous affine matrix for Frame. In AniCraft, a MovieClip Tint supplies RGB and its Tint amount supplies point alpha. Components use straight `0..1` RGBA, not premultiplied color. The first two components remain the position, preserving `.x/.y` and `[0]/[1]` bindings. Values are validated as finite `f32`; invalid values become defaults. `geometry:curves` is only a selector, never numeric JSON geometry; native geometry travels separately through `native.curves` (`Channel::NativeCurves(Vec<CurveFile>)`) on ExternalSource.

The ExternalSource NodeKernel injects Point/PointRgba/Matrix channels into its combined, raster-only and curves-only packets. A selector `Hand` appears under `Hand` and `points.Hand`; a frame appears under `frames.Hand` and `Hand` if not already taken. When requesting both types with the same name, the unqualified `Hand` is the Point and `frames.Hand` is the Matrix. No existing raster/nurbs packet channels are overwritten. Other nodes may inspect these typed packet channels by name.

Context parameter bindings also support nested object keys and indexes, for example `$geometry:points.Hand.x` and `$geometry:frames.Hand[0][2]`; map keys may contain periods. The Frame/Time Context convention is unchanged: they are frame units, not seconds.

Missing-object resolution and the four-control-point default NURBS are host responsibilities; standalone Context can only make point/matrix defaults. The source R43 implementation has unit tests for typed channels, binding navigation and fallback behavior, but is not a successful Cargo build until verified by the consuming projects.

## CORE-R73 — colored points from Tint

`ExternalSource` accepts legacy `[x,y]` values as `Channel::Point`, and six-value `[x,y,r,g,b,a]` values as `Channel::PointRgba`, under the same qualified and unqualified names. Invalid or nonfinite positions and out-of-range RGBA fall back to a zero Point. A stand-alone array of selectors keeps its legacy zero Point fallback. The Particle Emit kernel already uses `PointRgba` as an inherited birth color; there is no new node, GUI control or `.anicraft` schema change. Test with AC-R217 or later, and update consumers' Cargo.lock to the published revision.
