# Craft Compositor R56 — Packet data routing

- Particle Emit/Simulate no longer intentionally discard raster, raster info or other channels. Full requested raster ROI is preserved; raster emission samples geometry with a separate ROI.
- Particle Render chooses connected raster dimensions when present; otherwise it uses the configured fallback canvas whether or not Apply to input is selected, and creates a transparent RGBA raster with particle marks.
- DataFilter removes only explicitly unchecked channels from the incoming packet.
- DataMerge supports 2–32 inputs. A later input replaces a previous channel of the same name and type. Different types sharing a name are retained by adding a type suffix to the later channel name.
- Point produces multiple named channels with 2D coordinates and straight RGBA. Packet.point() continues to return 2D coordinates for existing consumers. The particle emitter also uses the named point's color as an emission tint.
- Added behavioral tests for DataFilter/merge/point and packet raster preservation, plus fallback dimension regression checks.
- Requires a rebuild of ComposeCraft, and a matching published Git revision; the API/serialized node enum additions are backward compatible with older saved graphs.
- Build/tests not run in the patch-authoring environment: cargo and rustc are unavailable.
