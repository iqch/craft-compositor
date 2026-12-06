# Craft Compositor R36 — Point fallback, Symmetry side selection

- `4Points`, `Symmetry` and `Line` use the authored manual coordinates when no matching named `Point` is carried by the source raster packet. This behavior is covered by raster evaluation tests with a packet containing no `Point` channels (including a missing non-empty selector).
- A named point is opt-in. Empty selectors never implicitly bind to a packet point; existing matching named points retain priority over manual values. `Point` coordinates are in source image pixels. `4Points`/`Symmetry` normalize them by the input dimensions; `Line` uses pixels directly.
- `Symmetry`'s `source_left` selection is corrected to match the visible left side of the directed axis in screen coordinates (Y grows downward). The same orientation applies to Mirror and Central/Sway. This corrects the previous reversed selection, so existing scripts with `source_left` explicitly set may need the checkbox toggled to retain the former visible result.
- Tests cover source-side behavior, Central/Sway direction, and actual outputs with no Point channels.

Static source checks only: Cargo/Rustc are unavailable here.
