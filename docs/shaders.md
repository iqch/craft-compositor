**Historical shader proposal.** This is not evidence that the described Natron/G’MIC/shader capabilities exist in the CORE-R70 engine. For implemented nodes inspect the current `NodeOp`/registry and [architecture](current-architecture.md).

# Shaders in ComposeCraft: Natron GLSL/Shadertoy and native WGSL

## Existing Natron shaders

Natron's Shadertoy OpenFX plug-in runs fragment shaders in GLSL (Shadertoy dialect), not WGSL. The entry point is `void mainImage(out vec4 fragColor, in vec2 fragCoord)`. Typical uniforms include `iResolution`, `iTime`, `iFrame`, and image inputs `iChannel0` through `iChannel3`. This is a GPU effect implemented by the plug-in's OpenGL host. The ComposeCraft OFX host cannot claim full Shadertoy execution merely because it can scan and instantiate the plug-in; the required OpenFX OpenGL host/render suites must work first. Do not silently replace Shadertoy with a CPU-only approximation.

Authoritative references:

- Natron 2.6 Shadertoy manual: https://natron.readthedocs.io/en/rb-2.6/plugins/net.sf.openfx.Shadertoy.html
- Plug-in source: https://github.com/NatronGitHub/openfx-misc/tree/master/Shadertoy
- Shadertoy presets and community examples: https://github.com/NatronGitHub/composecraft-plugins/tree/master/Shadertoy
- Community plug-ins: https://github.com/NatronGitHub/composecraft-plugins

The Shadertoy `.frag.glsl` presets shipped by Natron are independent of the JSON per-node parameter presets described in `docs/presets.md`. A GLSL program or its external texture resources must not be represented as a parameter-only preset without a resource-linking and shader-source contract.

## Proposed native WGSL kernel

A native `WGSL` node should be an independent composition kernel with a verified, shared GPU-backed rendering service usable in both the standalone ComposeCraft GUI and the embedded AniCraft/PhotoCraft runtime. It must not rely on obtaining the GUI's `wgpu` device, since the composition engine is GUI-independent.

Proposed stages:

1. Define a serialized node operation with shader source or an asset path, declared image inputs, typed parameters and an explicit output color/alpha contract.
2. Build a shared `wgpu` device/queue service with shader compilation and pipeline caching. Failed compilation reports diagnostics without losing the original graph.
3. Render input raster tiles as GPU textures with explicit channel layout, color space, premultiplied alpha, crop metadata and image-coordinate convention. Respect ROI and frame-dependent uniforms.
4. Support a direct GPU-output path where possible, and staging/readback only when CPU or disk consumers require it.
5. Add editable source, reload, per-frame parameter animation, validation, and diagnostic UI through the same command registry as other nodes.
6. Add deterministic CPU-side API tests plus GPU integration tests in standalone ComposeCraft and embedded hosts; support meaningful fallback/error behavior when a GPU is unavailable.

GLSL and WGSL are separate languages; GLSL sources cannot simply be passed to WGSL compilation. A shader language switch requires an explicit compiler/transpiler and compatibility policy. **This revision does not add a WGSL rendering node**; it documents the boundary rather than exposing an unimplemented effect.
