# Fit node (experimental pull kernel)

`Fit` is a two-input image-processing node registered in `composition-node-basic` and dispatched by `composition-node-registry`.

- Input 1 (required): named `raster` channel with source pixels. Source native dimensions are taken from the raster output description or the named `size` channel.
- Input 2 (optional): a raster or an `int[2]` named channel `size`; when disconnected or dimension metadata is unavailable, the configured fallback `width` and `height` are used (default `1920 x 1080`). In the first GUI integration, connected built-in raster nodes provide target size through their raster contracts.
- Output: named `raster`, mandatory `raster info`, engine-managed `dirty`, and passthrough metadata from the primary input. `size` is not automatically emitted. A separate source may supply the optional `size` (`int[2]`) channel to Fit's second input.

`bgcolor` is straight-alpha RGBA and defaults to `[0,0,0,0]`. `FitBorderMode::Color` samples this color outside the source image; `Clamp` repeats the nearest edge pixel, and `Periodic` wraps around. The `Fit` letterbox itself always uses `bgcolor`, independently of the border rule.

Modes:

- `fit`: uniform scale so the entire image remains visible; center the resulting letterbox.
- `fill`: independent horizontal/vertical scales to fill the target without letterbox (may distort the aspect ratio).
- `vfit`: uniform scale to match the **target height**; horizontal crop or padding may result, with `align` interpreted as left / center / right.
- `hfit`: uniform scale to match the **target width**; vertical crop or padding may result, with `align` interpreted as top / middle / bottom.

The mode names follow the usable alignment axes. The initial request described width/height with the opposite mapping from its requested alignment labels. This implementation favors consistent, effective alignment controls; the mapping can be revisited.

Interpolation, controlled independently of the fitting mode:

- `nearest_point` — 1 source pixel, no smoothing;
- `bilinear` — 2x2 taps;
- `bicubic` — Catmull–Rom kernel with 4x4 taps.

All samples use premultiplied linear RGBA. The kernel computes the source bounding ROI by inversely transforming the output ROI, adding the required interpolation taps. The file reader is not forced to return a full frame. When a periodic sample wraps, the bounding ROI can span most of the source image; a future optimization may split it into separate requests.

The new evaluator is accessed through `PacketExecutor`. Legacy full-frame code currently keeps `Fit` as a passthrough compatibility fallback; use a supported pull chain for actual resampling.

## Writer experiment

`Write.delay: u64` specifies milliseconds to pause **between successive stripe ROI requests**. It defaults to `0` when absent from older scripts. The first stripe starts immediately. The same setting applies to preview and disk export; preview sleeps in increments up to 10 ms so cancellation can be observed. The GUI limits it to `0..60000 ms`.

## 2026-11-22 update

In `fit` mode, `align` now chooses start/center/end alignment along both available axes. The `border` policy also applies to the letterbox: `color` uses `bgcolor`, `clamp` extends the nearest source edge, and `periodic` tiles the source. In `vfit`, alignment is horizontal; in `hfit`, alignment is vertical. Processing remains pull-ROI based and respects the selected nearest/bilinear/bicubic sampling radius.

`Write` now has independent `border` and `interpolation` fields, both defaulted for old documents. The Writer input is resampled through the same Fit sampling kernel with `fill` geometry; its output format declares the requested result dimensions. `Write` still writes files only in `DiskExport`; Preview processes stripes without filesystem writes.
