# CORE-R82 — PolyCurve geometry and source tile reuse

- Shared root-local -> canvas matrix helper for imported CurveFile controls; the inverse is used by CC-R154 for edits.
- Direct affine PolyCurve output-region rendering for an authored, untextured curve with constant Background/Solid source, and Over if applying to the source. Native file transforms are composed on a temporary copy, including debris-related source curves. Prepared geometry is cached (including CMS and transform); no source raster is produced for this path.
- Other deferred PolyCurve paths sample canonical 512px source tiles with a two-pixel filter halo, reusing the existing bounded packet cache rather than making per-batch tight rectangles. Nonaffine, textured, input-curve, mixed color/transform chains remain on this fallback. The exact source-canvas boundary is clipped at sample centers in the direct path; subpixel boundary coverage is not yet implemented.
- Regression source tests: root coordinate roundtrip, direct affine rendering/no Background execution, canonical tile seam and cache hits. Cargo and Windows execution pending.
