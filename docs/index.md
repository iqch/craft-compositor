# Craft Compositor documentation index

**Current documented runtime feature baseline: CORE-R70. Documentation revision: CORE-R72 (2026-12-10).** The revision and the set of test results are distinct; see [verification status](verification.md).

## Start here

| Audience / question | Current reference |
| --- | --- |
| What are the packages and their boundaries? | [Current architecture](current-architecture.md) |
| How do I run the independent CLI, set its **port**, or use the browser? | [CLI, HTTP and command-line options](cli.md) |
| Which HTTP routes exist and how long do virtual files last? | [CLI HTTP section](cli.md#http-api-and-server-lifetime) |
| How do I render Write into memory from a Rust host? | [Internal memory Writer API](memory-write.md) |
| Which channels does a packet carry, and when is data copied? | [Packet channels, provenance and dirty semantics](packet-channels.md) |
| Which operations are actually declared by Craft Compositor? | [Current Rust `NodeOp` inventory](implemented-nodes.md) |
| Why do Particle Render and Emit have different counts? | [Particle processing, feedback and ROI](particles.md), [diagnostics](node-diagnostics.md) |
| How do I read execution time and cache hits? | [Node diagnostics](node-diagnostics.md) |
| How do ComposeCraft/AniCraft link and update the core? | [Consumer integration](consumer-integration.md) |
| What has actually passed tests? | [Build and acceptance checklist](verification.md) |

## Additional current technical references

- [Execution context and frame/time semantics](execution-context.md)
- [Parameter references and AnimCurve](parameter-bindings.md)
- [Native NURBS and PolyCurve](polycurve-nurbs.md)
- [Named geometry](geometry-context.md)
- [RasterInfo and image dimensions](raster-info.md)
- [Parallel ROI engine](parallel-rendering.md) (contains **historical R17/R18 design assumptions**, see banner)
- [OFX host](ofx-host.md) (long-running compatibility notes; inspect code before promising behavior)

## Historical or proposed material

`docs/progress/`, `io-transports.md`, `render-engine.md`, `composition-core-engine.md`, `shaders.md` and `node-catalog.md` contain release history, old planning, or external catalogs. These may be useful background but are **not the present API inventory**. In particular, the Natron catalog is not a list of implemented Craft Compositor nodes, and a proposed transport-agent/socket protocol is not the CLI's HTTP `/render` API.

## Contributor rule

For any new feature update this index and its **current** contract document, link the new progress note, and distinguish source-level implementation from a verified Windows run. When changing the runtime revision label, keep root `REVISION` and `composecraft-runtime::SOURCE_REVISION` identical (there is an automated test for this). Avoid changing the frozen `composition-core::SOURCE_REVISION` merely to label releases. Do not stage/publish without permission.
