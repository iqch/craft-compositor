# Packet channels, provenance and zero-copy transport (R56–R70; current)

This is the **current contract** for `composition-node-api::Packet` and `PacketExecutor`. The original historical design documents can describe earlier raster-only paths; the packet itself may contain many named raster and non-raster channels simultaneously.

## Channel payloads and ownership

A `Packet` owns a keyed collection of `Channel` values. These include raster, raster information, native and authored curves, splines, points with optional RGBA, matrices, particles, parameters and generic data. A raster stores `Arc<[Pixel]>`; particle systems, most geometry and binary payloads also use `Arc`-backed allocations. Cloning a `Packet` or passing an unchanged channel must **not clone pixel/particle arrays**. A kernel that actually changes pixel values produces new pixels for that channel only; unrelated named data should be forwarded.

`changed_channels` uses shared-allocation identity for large immutable channel types and value equality for small types. This is **not** an expensive per-pixel comparison. As a consequence, producing a different allocation for otherwise identical raster pixels counts as a changed channel. Zero-copy refers to unchanged payload storage, not to avoiding all lightweight `Arc`/map/metadata clones or to rendering without allocating any output pixels.

**CORE-R73 host point transport.** `ExternalSource` preserves legacy named `[x,y]` JSON geometry as `Point` and converts a named `[x,y,r,g,b,a]` value to `PointRgba`, with its RGBA channels in straight `0..1` range. A `PointRgba` carries the same `point(name)` coordinates as `Point` and additionally supplies colour to consumers such as `Particle Emit` without introducing a new output socket. AniCraft AC-R217 authors this six-component form only when the named MovieClip instance uses Tint; Tint amount maps directly to point alpha. See [geometry Context contract](geometry-context.md).

## `dirty` versus invalidation

- Public packet channel `dirty` (`Channel::Dirty(Arc<[String]>)`) is a sorted, deduplicated list of **channel names created, changed or removed by the currently evaluated node**. Example: `["particles", "raster"]`. The list describes that node's change, not the full history of all upstream changes.
- `Packet::dirty_channels()` reads the list; `set_dirty_channels()` writes it. An unchanged pass-through does not claim an upstream dirty list as its own changes.
- Internal `DirtyStamp` / `Packet::dirty()` and executor invalidation tracking are separate. They remain responsible for cached-output freshness and notifications. **Do not use the public dirty channel as a cache generation counter.**
- Deletion is represented by an absent channel name in the output plus its name in `dirty`. No origin record can remain on the output for a deleted channel.

## Creation and modification metadata

Each **present** channel can carry independent sidecar records. Their field names in the Rust API are:

| Metadata | Fields | Meaning |
| --- | --- | --- |
| `ChannelOrigin` | `creator_node`, `frame`, `composition_time_seconds`, `created_unix_ns` | Node that originally created the channel and the timeline/wall-clock instant of creation. |
| `ChannelModification` | `node`, `frame`, `composition_time_seconds`, `timestamp_unix_ns` | Node and instant of the **latest change** to that channel. |

`composition_time_seconds` is time on the composition timeline; the `*_unix_ns` values are wall-clock nanoseconds since Unix epoch and describe actual evaluation time. A pass-through must preserve both records. A changed channel retains the **creator** when inherited and updates **last modification**. A new channel receives its creation record at evaluation and an associated change record when it is listed in `dirty`. Provenance metadata is outside the large pixel/particle payload, so it can change without copying those buffers.

When data is merged, the selected/winning input supplies its prior origin where data is inherited; changing/replacing a channel is distinct from creating a channel from nothing. The executor resolves inherited metadata using observed input channels. Provenance is currently **execution metadata**, not a persistent audit database: recomputing a graph from scratch may produce different wall-clock timestamps. Do not infer exact causality across separate executions solely from wall-clock time.

## Relevant node behavior

- `DataFilter` removes excluded channel names; these removals appear in `dirty`. Surviving channels retain their contents and creation history.
- `DataMerge` combines input channels using its precedence rules; the winning channel retains its payload/provenance where applicable. Distinct names and types must not be silently discarded.
- `Push`/`Pull` transport complete packets through the temporal cache, including named geometry/points/particles/raster and metadata; they are not pixel-processing operations. Do not reassign creation provenance merely because a channel was retrieved for another frame.
- `Particle Emit` and `Particle Simulate` work with the `particles` channel and should leave unrelated data untouched; `Particle Render` generates or composites raster pixels while retaining particle data.
- `PolyCurve` with a raster input composites curve pixels onto it and retains other named channels. **Without a raster input it outputs curve/spline and inherited named data without allocating a full-frame raster.** Downstream callers needing pixels must explicitly provide a raster input, e.g. transparent Background. A data-only output must be read via `request_frame`, not `request_native_frame`/`native_raster_size`, which require raster.
- Viewer/Writer, containers, effects and other operations use the shared executor's channel semantics. Some kernels are specialized: do not assume all 49 node implementations have identical raster/ROI behavior.

## Coverage and verification

The executor's shared handling applies to the 49 `NodeOp` types in [R61 channel tracking](progress/2026-12-09-r61-channel-tracking.md): 16 source/generator, 25 processing/pass-through and 8 service/routing operations. This records **contract coverage**, not proof of 49 independently validated implementations. Important focused regressions cover Point/particles transport, DataFilter/DataMerge, and PolyCurve data-only behavior. In particular, R63 corrected tests that wrongly used raster-only APIs to inspect data-only outputs.

For performance diagnosis use the actual node execution/cache-hit counters before concluding that a heavy `Arc` payload was copied. See [node diagnostics](node-diagnostics.md) and [particle feedback](particles.md).

## CORE-R65: absent temporal input is absence, not a transparent image

On a missing Push Fallback socket (at its forced fallback frame), Push returns no user payload channels; it does **not** create a transparent or default-resolution raster. The Push node still evaluates and caches its actual primary packet as history when a primary source is connected. A subsequent Pull receives that saved history, not the empty forced-frame display output. A missing Pull history or missing Push owner likewise returns no user payload channels. A connected explicit fallback continues to preserve the existing full-packet behavior. The executor may add its internal `dirty` channel to evaluated packets; this is diagnostic metadata, not user image or particle data.

## Rendering/transport separation (CORE-R70)

The same packet semantics apply to `Preview`, `DiskExport` and `MemoryExport` execution contexts. A memory export **does not** add a new packet channel or reinterpret Writer JSON: the sink collects requested raster stripes and encodes an image after evaluation. Encoded bytes are a **file-format output**, not a new internal zero-copy RGBA channel; for raw pixels/geometry use typed packet APIs. CLI `--server` is a separate host of `MemoryExport`; see [memory-write](memory-write.md).
