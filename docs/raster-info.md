# Raster-info output channel

Every output packet containing the named `raster` channel also contains a reserved `raster info` channel. The engine enforces this as an output invariant before placing packets in its cache. The channel carries `RasterInfo`, which includes:

- A nonzero `[width, height]` in `format.dimensions`.
- `format.pixel_aspect_ratio` (default 1.0 when the source does not specify a value).
- The ordered component names, their count, internal sample-storage format and alpha representation.
- Optional `source_sample_format` and color-space metadata where known.
- Optional `ndc_bounds: [left,bottom,right,top]`, validated to be finite and ordered.

The `size` (`int[2]`) channel is now opt-in. Raster producers no longer advertise or inject it automatically. Nodes that explicitly produce `size` can still supply it to consumers such as Fit; existing serialized packets using the legacy JSON array remain readable. The required `dirty` channel still contains a timestamp plus revision. The `raster info` channel is also part of `raster_output()` contract descriptors, so consumers can inspect it without requesting a large pixel ROI. For file Read, dimensions are retrieved from the image header rather than decoding pixels. The source's native bit depth may remain unspecified until the decoder has loaded its first image; internal execution uses float RGBA.

Writer uses the upstream raster's dimensions to inverse-map requested output strips, and the selected border/interpolation settings determine which taps actually need to be requested. The NDC field is reserved for custom adapters that represent an offset/crop in normalized composition coordinates; this patch exposes and validates NDC metadata but does **not** yet apply custom NDC placement during Writer sampling.

The GUI output-socket tooltip hides `dirty` and default socket names while listing named output channels, including `raster info`.

## Writer output-resolution selection

Writer now serializes `force_resolution: bool` (default `true` for existing JSON documents). When enabled and the Writer `format` contains dimensions, those dimensions determine the render canvas and the existing border/interpolation resampling behavior. Newly created GUI Writer nodes save the displayed 1920×1080 size explicitly. When disabled, the saved dimensions remain available for later re-enabling but are not applied: Writer inherits the input `raster info` dimensions. The output declaration, Viewer canvas, scanline requests and disk encoder use that same derived resolution. If the input cannot declare nonzero raster dimensions, preparation returns an error rather than inventing a size. This does not change the independent `size: int[2]` metadata channel or implement NDC placement.

## Merge, Grade and ColorCorrect raster output

Grade and ColorCorrect now expose named `raster` packets through independent pull kernels; their `raster info` and format are inherited from input 1. Their pixel processing affects color, not raster geometry.

Merge declares an explicit `format_source` of `a` or `b` (`b` is the backward-compatible default). A is its first raster input/foreground and B its second raster input/background. The chosen input determines output dimensions and the full `RasterFormat`; named non-raster metadata is copied from that input. Input rasters are placed at the same origin without resizing. Regions outside an input are transparent. Both input raster dimensions must be known; otherwise Merge preparation/evaluation returns an error. Switching the format source changes the canvas seen by Viewer and by Writer when Writer's `Force resolution` is off. If Writer's `Force resolution` is on, Writer retains its independent output-size override and resampling behavior.


## 2026-11-22: legacy raster size inheritance

The packet/pull path already propagates input raster format through Grade and ColorCorrect, while Merge selects format source A/B. Revision `CC-VIEW-HOLD-RASTER-R03` additionally resolves dimensions before rendering through the legacy/full-frame evaluator. The project canvas default (640×360) is no longer used when the output chain declares an inherited raster size. This includes unsupported-by-pull Reader formats when file metadata can be read. Unknown node formats still retain a project-canvas fallback; OpenFX format negotiation remains future work.

## CC-OFX-PULL-R04 — OFX dimensions and metadata

OFX output dimensions are negotiated using `GetRegionOfDefinition`. Nonzero coordinate origins are preserved in `raster info.ndc_bounds`; pixels are requested through zero-based packet coordinates and translated to OFX render windows by the native bridge. OFX plugins may declare dimensions different from their inputs. Grade, ColorCorrect, Pan and Merge retain their existing declared-size rules. The old full-frame evaluator and its 640×360 default fallback are removed from the active build. Source-format metadata for file Readers is available independently of decoding, including BMP/TIFF/EXR.

## CC R12.32: Crop-aware Pan and Merge

`crop_bounds` is the optional valid-data rectangle `[left, top, right, bottom]` in half-open raster pixel coordinates; a missing crop means the whole input format is potentially valid. The raster canvas size is unchanged by this metadata. Pan discards input sampling taps outside this rectangle before bilinear filtering, transforms the crop through its own scale and translation, and clips the result to its output format. Merge independently masks A and B outside their crops, preserves its chosen format-source dimensions and writes the bounding union of the participating valid areas. At `mix=0`, only B contributes valid pixels. When an ROI does not overlap an input raster, Merge still requests a minimal metadata probe to preserve correct global crop bounds across output tiles.

A fully empty valid-data area does not currently have a distinct serializable `crop_bounds` representation (zero-area rectangles fail validation). Consequently when Pan translates the entire crop outside the canvas, or Merge sees only empty input regions, pixels are correctly transparent but the missing crop metadata can be read as unrestricted by later operations. A future version should add an explicit empty-extent type and propagate it through every kernel, Viewer and Writer.
