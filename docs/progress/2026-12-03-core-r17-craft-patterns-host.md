# Craft Compositor CORE-R17 — procedural field nodes

R17 extends the CORE-R16 source candidate, without copying any `craft-patterns` code into this repository. Workspace Git dependency targets `https://github.com/iqch/craft-patterns.git` branch `main`.

Three NodeOp variants: Pattern (scalar grayscale source), VectorField (signed XY in R/G, blue zero, alpha one), and Displace (input image + signed XY field). `Pattern::ALL` presets are displayed using upstream names; serialized keys now use stable Rust variant names (`CellularSecond` rather than a UI label), while existing display-name keys from R16 are accepted. A single API exposes the complete 25-preset catalog to UI consumers.

The field samplers use absolute ROI pixel coordinates, `Context.time` in frame units via the graph's `$time` binding and no FPS conversion. Tests inherited from R16 cover ROI, seed, subframe, vector modes, periodicity and a Displace consumer. The owner must publish R17, refresh ComposeCraft's Git resolution and run Cargo checks before declaring a verified integration.
