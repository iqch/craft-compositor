# CORE-R45 — Particle feedback contract and parallel kernels

- Particle Emit accepts a generic packet from Pull or any other producer. It appends to an existing system or creates the configured named system. The optional second port is only a separate geometry feed, not a Previous particles connection. Existing matrix/name/particle identities are preserved.
- Push and Pull require no special particle logic; they store and transfer existing typed packets unchanged. Frame order remains explicit.
- Emission uses frame-seeded, index-stable Rayon generation, CDF sampling of curves and raster densities. Simulation parallelizes independent particle updates.
- Particle renderer bins projected primitives by 64-row stripes; stripes are parallel, pixels exclusive, particle alpha-compositing order stable.
- The engine's existing parallel ROI scheduler is retained. Large independent particle kernels use a common global Rayon pool; no per-frame thread pools.
- Added packet feedback/geometry, large-batch determinism, simulation and serial/parallel render equivalence tests. Rust and Windows builds have not been run in the authoring environment.
