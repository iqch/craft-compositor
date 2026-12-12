# Node operation inventory — CORE-R70 source

This list is derived from the **current Rust `composition_core::NodeOp` enum**, not from the historical Natron/G'MIC catalog. It identifies operations represented in the common graph model; it is **not** a promise that every operation is exposed by every consumer GUI, that every external OFX plugin is installed, or that every operation has passed independent Windows validation. The operation's serialized `kind` uses `snake_case` (for example, `ParticleRender` becomes `particle_render`).

| Group | `NodeOp` variants in source | Notes |
| --- | --- | --- |
| Raster/image sources | `Solid`, `Background`, `Checkerboard`, `Read`, `ImageInput`, `ExternalSource` | `ExternalSource` depends on a host-supplied source; `Read` resolves image/sequence paths at evaluation. |
| Procedural/curve sources | `Pattern`, `VectorField`, `Shape`, `Ramp`, `PolyCurve`, `CurveRegion`, `SdfMeta`, `AnimCurve`, `Point` | `PolyCurve` can emit geometry without raster. `AnimCurve` provides parameter animation, not a raster image. |
| Image processing and composite | `Displace`, `Fit`, `Crop`, `Pan`, `Exposure`, `Invert`, `Grade`, `ColorCorrect`, `Over`, `Merge`, `ChannelMath`, `RasterMix`, `ChannelShuffle`, `AlphaMult`, `Flip`, `FourPoints`, `Symmetry`, `Line` | Blend/alpha/crop behavior is defined by individual kernels. `Merge` includes `Transient`. |
| Packet/geometry routing | `DataFilter`, `DataMerge`, `CurveSelect` | Named packet/geometry channels can travel independently of pixels. |
| Particles and feedback | `ParticleEmit`, `ParticleSimulate`, `ParticleModify`, `ParticleRender`, `Push`, `Pull` | Temporal packets and frame-global particle-data caching have special ROI contracts. |
| Output and graph structure | `Viewer`, `Output`, `Write`, `Placeholder`, `Container`, `ContainerInput`, `ContainerOutput` | `Write` has two **internal execution contexts** for disk and memory export; this is not an extra node type. |
| Plugin host | `Ofx` | External plugin identity and compatibility are controlled by the native OFX host. |

`Write.renderable` defaults to `false`; standalone CLI `--render` and HTTP `--server` select only non-disabled renderable Writers unless HTTP falls back to a connected Viewer. Runtime Writer settings include filename/format, frame bounds/increment, ROI row count, force-resolution, delay, Fit border and interpolation. `MemoryExport` uses the *same* serialized operation rather than adding `WriteMemory`/`VirtualFile` node kinds.

For channel semantics see [packet channels](packet-channels.md), for connected particle behavior [particles](particles.md), and for the exact current module ownership [architecture](current-architecture.md). The Natron [external reference catalog](node-catalog.md) is not an implementation inventory.
