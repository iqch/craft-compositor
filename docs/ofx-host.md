## CC-OFX-OPTIONAL-MATRIX-CONTRACT-R12.15 — missing optional image-property dimensions

The native property suite returns `kOfxStatErrUnknown` for absent properties. Earlier code also assigned `-1` to an absent property's output argument in `propGetDimension`. Some OFX C++ image wrappers check the returned dimension to decide whether an optional `OfxPropMatrix3x3` exists and then try to access the array if the count is nonzero, even if the status is unknown. With `-1`, that check could take the wrong path and abort plugin Render before `clipGetImage Output`.

A missing property's dimension is now set to zero while the unknown-property return status remains unchanged. This fixes the output-value contract without faking image transforms or altering current float32 RGBA buffers. The native regression checks missing inverse-distortion and matrix properties, confirms the plugin continues through Output, and verifies pixel correctness. It fails against the previous source and passes with this patch. Native tests 23/23 pass with sanitizers. Real Arena Swirl execution on Windows is pending; additional incompatibilities may remain.

## CC-OFX-BROWSER-RESIZE-TRACE-R12.10 — browser resizing and OFX image property probes

OpenFX browser dimensions now remain bounded and user-resizable, with independent scrolling and a reset of the old oversized window state. The native OFX host records missing image/clip/parameter properties during failed rendering; these are probes, not a proven cause of Arena Swirl status 4. No multi-plane support is advertised. See `docs/progress/2026-11-23-ofx-browser-resize-trace-r12-10.md`. Native fixtures 19/19 passed with GCC ASan/UBSan; Rust/Windows GUI and Arena validation pending.

## Context negotiation and descriptor diagnostics — R12.8

The host now negotiates declared Filter, General and Generator contexts against its own context list and can continue to a second compatible context when `DescribeInContext` rejects the first with missing-host-feature or unsupported status. It discards all clips and parameters created during the rejected description and restores pre-context effect/parameter-set properties before retrying. Failures report each attempted context and last unresolved parameter/clip/descriptor property, which may be an optional probe rather than the cause. No new suite or pixel capabilities are advertised, and the existing G'MIC profile is unchanged. See `docs/progress/2026-11-23-ofx-context-negotiation.md`.

## OFX descriptor array contract — CC-OFX-DESCRIPTOR-ARRAYS-R12.4

OpenFX Support libraries in the supplied Natron 2.6 source implement `ImageEffectDescriptor::addSupportedContext()` and `addSupportedBitDepth()` by calling `propGetDimension()` on `OfxImageEffectPropSupportedContexts` and `OfxImageEffectPropSupportedPixelDepths` **before adding the first value**. Arena's `ArcPluginFactory::describe()` exercises both calls. R12.3 did not define those effect descriptor properties until the plug-in wrote a value. The host returned `kOfxStatErrUnknown` for the initial dimensions; the plug-in could propagate `kOfxStatErrMissingHostFeature` at `OfxActionDescribe`. This explains the exact missing effect property in the operator's R12.3 log; the optional HWndInteractSuite request is unrelated to this failure.

The native property store now supports declaring typed properties with a zero-length value array, where `propGetDimension()` returns success with dimension 0. The effect descriptor starts with empty supported-contexts, supported-pixel-depths, and clip-preference-slave lists; the parameter set starts with an empty page order. Choice and Page parameter descriptors likewise start with zero-length option/child lists, and clearing these lists keeps the property declared. Empty properties remain present when a property set is cloned. These are default data structures for features already supported; no optional suite is faked, no additional OFX rendering capability is advertised and G'MIC's RGBA/full-frame compatibility path is unchanged.

An independently authored fixture mirrors Arena/Natron Support's `GetDimension → SetString(index=dimension)` pattern for effect context, pixel depth, Choice options and Page children, including resetting and appending the Choice option again. The fixture fails on R12.3 and succeeds after this patch. Eleven native fixtures pass with GCC `-Wall -Wextra -Werror` and ASan/UBSan. The actual Windows `Arena.ofx` has not been executed here; a later failure at `DescribeInContext`, instance creation or rendering may identify other unsupported host contracts.

# OpenFX host integrated into the pull/ROI graph engine

Revision: `CC-OFX-PULL-R04`.

The native OpenFX V1 host remains in `crates/composecraft-ofx/native`, with a safe Rust bridge in `composecraft-ofx`. The graph execution adapter is independently compiled as `composition-node-ofx` and registered in `composition-node-registry` as `ofx`. No legacy graph effect callbacks or fallback renderer are required.

Active route: `PreparedGraph → composition-engine::PacketExecutor → NodeRegistry → OfxKernel → composecraft-ofx → native OFX action suite → Packet(raster, raster info, dirty)`.

The OFX output size is negotiated with `GetRegionOfDefinition` and returned to the graph before scheduling raster requests. Render windows use the plugin's canonical output origin, even when this is nonzero. Input clips retain individual RoD, image bounds, row bytes and connected state.

For plugins advertising tile support, each output ROI is translated to an OFX render window; the kernel calls `GetRegionsOfInterest`, clips the specified input rectangles to the source RoD, requests those source pixel regions from the upstream pull engine, and renders an output buffer for that window only. The test fixture has verified RoD, requested input ROI, and output tile coordinates. If an effect does not implement `GetRegionsOfInterest`, the OFX default (same region as output) applies. For plugins without tiles, the kernel evaluates full inputs and a full output once per node/frame/generation; an internal `OnceLock` protects against duplicate concurrent full-image renders and serves subsequent ROI requests from memory.

The host negotiates `GetClipPreferences` for RGBA float32 inputs and outputs; incompatible component/depth requests fail explicitly. It queries `GetFramesNeeded` on render and rejects effects demanding frames other than the current one because temporal input acquisition is not yet supported. It does not silently substitute the current frame. The native host still creates a new plugin instance for each describe, RoI negotiation and render call. Installed third-party plugin behavior is not verified.

The following sections describe OFX action/suite coverage and Windows acceptance checks; historical callback implementation notes in prior revisions do not apply to the new execution path.

## Implemented actions

The host calls `setHost`, `OfxActionLoad`, `OfxActionDescribe`, `OfxImageEffectActionDescribeInContext`, `OfxActionCreateInstance`, optional begin-sequence render, `OfxImageEffectActionRender`, optional end-sequence render, `OfxActionDestroyInstance` and `OfxActionUnload`. It selects a supported context from Filter, General and Generator. An unsupported context or failed plugin action is returned as an error, not silently replaced by a passthrough.

An instance is currently constructed and destroyed for each render request; it is deliberately simple and correct for basic independent-frame effects, rather than an efficient, persistent OFX process cache. Longer-lived instances and proper sequence-level scheduling are next steps.

## Implemented suites

| Suite | Version | Scope |
|---|---:|---|
| Property | 1 | Scalar/indexed and array values for string, double, integer and opaque pointer; dimensions and reset |
| Image Effect | 1 | Effect/parameter property handles; clip definition and discovery; image acquisition/release; region of definition; abort; effect image memory |
| Parameter | 1 | Parameter definitions, handles, numeric/vector/color/string defaults and overrides, constant value/time queries, derivatives and integrals, editing grouping; keyframe queries report zero keys |
| Memory | 1 | Allocation and release |
| MultiThread | 1 | Serial dispatch over all requested callback indices, one advertised CPU, mutex operations |
| Message | 1/2 | Formatted diagnostics, persistent instance messages, noninteractive replies |
| Progress | 1 | Begin/update/end hooks; no GUI progress plumbing yet |
| TimeLine | 1 | Current time, current render time update and provisional project bounds |

Advanced suites that are not provided return null from `fetchSuite`. Animation key creation explicitly reports unsupported. Do not claim that these suites implement the entire OpenFX standard.

## Agent and GUI commands

- `ofx.scan` inventories plugins under `OFX_PLUGIN_PATH` and the platform's OFX plugin directories.
- `ofx.describe` takes `path` and `identifier` and returns `context`, ordered `inputs` and `parameters` with `name`, `parameter_type` and `default_value`.
- `ofx.add` takes `path` and `identifier`, verifies the plugin exists in the scanned catalog, discovers its input clips and creates an OFX graph node.
- `ofx.parameter.set` takes node `id`, parameter `name` and a JSON scalar, string, boolean or 2–4-number array. Parameters remain in the node's JSON project representation and are picked up when rendering.

The Properties inspector can use **Load Controls** to populate fields from the actual plugin descriptor without overwriting already stored overrides. Controls for scalar, boolean, string and numeric vector parameters are available. Complex OFX parameter UI, pages, choices, interact handles and custom controls are not yet a full fidelity Natron UI implementation.

## Integration and data ownership

The former `render_with_inputs_and_effects` hook is removed. Applications link directly to `composition-core` and `composition-engine`; OFX is dispatched through `NodeRegistry`. No native host dependency is required in `composition-core` itself.

OFX image memory handles are produced for the duration of `clipGetImage`/`clipReleaseImage`. Incoming frame buffers and the Output buffer are owned by the Rust caller and remain valid during the synchronous render call. The host copies the result back into a `composition-core::Frame` with premultiplied float RGBA pixels.

## Verification

A small OFX effect fixture is linked into the native host's unit tests. The fixture obtains Property, Image Effect and Parameter suites; declares Source and Output clips and a gain parameter; receives frame 7; multiplies the input RGB channels and returns the alpha unchanged. The native host fixture was compiled and run with GCC, AddressSanitizer and UndefinedBehaviorSanitizer in the authoring environment and returned success. This verifies the C ABI path, **not** the complete Rust application or installed third-party effects.

Windows acceptance:

```cmd
scripts\build\build.cmd rebuild
scripts\build\build.cmd test
scripts\build\build.cmd run
```

Then, with an OFX plugin you trust, open `Layout → OpenFX Plugins…`, add a compatible filter, connect a source, use **Load Controls**, and test a frame in Viewer. Save/reopen the project and render a Write frame. Review `composecraft-build-*.log` for native toolchain/ABI diagnostics if the build fails.

## Limits to address before declaring full OpenFX compatibility

1. C ABI coverage is version 1 suites for basic CPU image effects, not every OpenFX 1.5 extension (interact/overlay, advanced messages and progress variants, dialogs, GPU/OpenGL/CUDA/Metal, planes, color-management extensions).
2. Descriptor and instance data currently share an internal host representation. Replace this with fully isolated descriptors and per-instance handles before relying on complex stateful plugins.
3. Clip preferences, regions of interest, frames-needed, temporal image fetching, fields, host-managed tiling and multiple component types need full OFX action support.
4. Parameter animation/keyframes, choice labels, nested pages, interact handles and custom parameter GUI require further implementation.
5. The host currently creates a fresh instance for each frame. Add persistent instance caches, sequence scheduling, robust abort/progress integration and thread-safety constraints.
6. A native OFX plugin executes in the application's process and can crash or compromise it. Only load trusted installed plugins. A separate sandboxed worker process is recommended before enabling network-originated plugin loading, shared-agent execution or untrusted plugin installations.
7. Testing must include real third-party OFX plugins of differing contexts, parameter types and bit-depth requirements; the fixture test alone cannot establish vendor compatibility.

## License and provenance

The `native/include/ofx*.h` files are copies of Open Effects Association public OpenFX C headers bundled with the supplied original ComposeCraft sources. Their third-party BSD-style copyright and license notices remain intact. The host implementation in `native/{host,properties,parameters,suites,fixture}.c` is independently written and does not transplant GPL Natron's application or host implementation.

Primary specification: [OpenFX generic core API](https://openfx.readthedocs.io/en/main/Reference/ofxCoreAPI.html), [Image Effect API](https://openfx.readthedocs.io/en/main/Reference/ofxImageEffectAPI.html) and [Image Clip Suite](https://openfx.readthedocs.io/en/main/Reference/suites/ofxImageEffectSuiteReference.html).

## Search paths for installed OpenFX effects

The scanner checks `OFX_PLUGIN_PATH` before platform defaults. On Windows, separate multiple paths using `;`, for example:

```cmd
set "OFX_PLUGIN_PATH=C:\OFX\Plugins;D:\Effects\OFX"
```

The default Windows location is `C:\Program Files\Common Files\OFX\Plugins`, also resolved using `%CommonProgramFiles%` when available. The scanner walks installed bundles recursively to discover `.ofx` binaries; this configuration affects plugin discovery only and does not by itself guarantee the host can execute a given plugin.

## Diagnosing failed effect creation in the GUI

The OpenFX Plugins browser provides **Add effect node**, **Inspect**, and a persistent diagnostic report above the effects list. Inspect performs host initialization and descriptor inspection without modifying the graph. Add performs the full discovery, initialization and graph-insertion sequence.

The report displays the operation, plugin identifier, exact binary path, outcome, and error text returned by the controller. **Copy diagnostics** copies all fields as plain text. Failed initialization is never silently treated as a successful node insertion; a successful insertion selects the created node and places it near the visible center of Node Graph.

The native host now identifies which lifecycle stage failed (Load, Describe, DescribeInContext, format validation, CreateInstance), the OFX status and a short interpretation. When the plugin requests a suite that the host cannot provide, the report also identifies the last unavailable suite and requested version. This is a diagnostic aid; it does not implement that suite. A plugin may report `kOfxStatErrMissingHostFeature` for reasons other than suite lookup.

A library that is absent from the discovered catalog, fails to load, does not export standard OFX entry points, or fails host initialization produces a visible refusal with its specific error. Plugin discovery alone remains distinct from initialization and successful rendering.

To reproduce an error, open **Layout → OpenFX Plugins**, rescan, press **Inspect** or **Add effect node**, then copy the report. The report is not automatically saved into project JSON; it may include local filesystem paths. Keep it with a user-supplied build log when diagnosing plugin compatibility.

## RGB/Alpha clip preference support (2026-11-22, R06)

Clip component negotiation now accepts float32 RGBA, RGB and Alpha formats declared by the plugin. The native host advertises these formats, validates a requested format against the individual clip's advertised capabilities, and reports the rejected component or depth if negotiation fails. Buffers exchanged with the GUI-independent compositor remain RGBA float32; the OFX boundary packs/unpacks RGB and Alpha buffers using the negotiated channel count and row stride. RGB outputs have alpha 1; Alpha outputs have zero RGB. The host accepts `OfxImageComponentNone` for optional disconnected inputs. Byte/short/half pixel depths and custom component layouts are not yet supported. Third-party G'MIC compatibility still requires actual Windows tests.

## Component preference interoperability (CC-OFX-COMPONENTS-R09)

The native host advertises RGBA, RGB and Alpha float32 in its host capabilities. During `OfxImageEffectActionGetClipPreferences`, a plugin may request one of those host-supported component layouts even if the clip's `OfxImageEffectPropSupportedComponents` descriptor currently lists only RGBA. The descriptor is still used to pick the initial preferred component layout at instance creation. This resolves the G'MIC `Chessboard` report `OFX clip Output requested unsupported components 'OfxImageComponentAlpha'` in the negotiation layer without disabling validation.

The host still rejects unknown component names, unsupported float depths and mismatched temporal frames. Output Alpha is converted to internal RGBA with RGB set to zero; output RGB is converted with alpha set to 1. Input packers receive matching component counts and row strides. Disconnected optional inputs may request `OfxImageComponentNone` as before. This change does not establish compatibility with every third-party OFX plugin, since plugin-specific render actions may still fail.

The C fixture adds two cases: an effect with an RGBA-only clip descriptor whose clip preferences request Alpha, and one requesting RGB. The first failed against the R08 host and both pass after R09; all existing native suite tests also pass with GCC, AddressSanitizer and UndefinedBehaviorSanitizer. Rust workspace compilation and Windows testing with G'MIC are still outstanding.

## Execution diagnostics in the GUI (CC-OFX-RENDER-TRACE-R08)

Open **Window → Diagnostics…**. The existing IPC diagnostics window now also supports **Capture OFX**, **Refresh Viewer**, **Copy all**, and **Clear**. Capture is enabled while the window is open and its checkbox is selected; closing the window disables tracing to avoid work during routine rendering. The optional `CC_DIAG_WINDOW` environment setting still opens the same window at startup.

Press **Refresh Viewer** to record a reproducible attempt. The first lines identify the selected Viewer output, frame and OFX nodes reachable through graph connections. If the reachable list is empty, an OpenFX node is not in the active Viewer path. Otherwise the log records the OFX node ID, name, plugin identifier and library, output format negotiation, RoD, input dimensions and region requests, full-frame cache misses, input pixels, native rendering and output pixel samples. Errors are tagged with `OFX extent ERROR`, `OFX ROI ERROR`, `OFX input ERROR`, `OFX native render ERROR` or `OFX evaluate ERROR` and retain the returned low-level host error. A failed Viewer request appears as `VIEWER ERROR`.

Sample statistics report up to 2048 pixels per logged raster: counts of nonzero alpha, nonzero RGB and nonfinite samples, plus alpha range. These sample statistics help distinguish a missing result from a valid fully transparent or black result; they are not a full-frame proof of non-emptiness. For tile effects, multiple ROI events can appear. For non-tile effects, the full-frame cache avoids repeated native renders within the same generation. The trace buffer is bounded and remains in memory; it is not saved in the document. `Copy all` collects it for bug reports. The output can include local plugin paths and source names, so review it before sharing.

The instrumentation observes the existing OpenFX code path; it does not add missing plugin suites, make a previously incompatible plugin work, or prove interoperability with a particular installed plugin. When reporting failure, include the first ERROR line and the immediately preceding extent, ROI, input and native render entries.

## R09.1 safety gate following native-process hang (2026-11-23)

After R09, the Windows operator reported a hang followed by a process crash during OFX evaluation. A causal crash dump is not available. R09 had relaxed the constraint on `GetClipPreferences` by accepting host-supported layouts even when the corresponding clip descriptor did not advertise them. Because output allocation uses the requested channel count, a plugin that continues to write a different layout could corrupt memory.

`CC-OFX-SAFE-NEGOTIATION-R09.1` requires both host support and clip advertisement for each requested component layout, with an explicit diagnostic message when the host supports the format but the clip does not declare it. RGBA/RGB/Alpha float32 are still executable when declared by the clip. The prior workaround for `eu.gmic.Chessboard` is removed as unsafe; the earlier `unsupported components` diagnostic may return.

Third-party OFX code currently runs in the GUI process. Safe execution, timeout handling and complete fault containment require a dedicated worker process. This patch only restores strict negotiation; it does not claim to make external plugins crash-proof. Capture an Application Error faulting-module entry or crash dump if instability remains with a correctly declared plugin.

## G'MIC RGBA full-frame compatibility (CC-OFX-GMIC-RGBA-COMPAT-R09.2)

In the original full-frame host, `eu.gmic.*` effects were presented with a single RGBA float32 component layout, no host tile support, and no `GetClipPreferences` call. After migration to the pull/ROI evaluator the host began requesting clip preferences, which caused tested G'MIC effects to request `OfxImageComponentAlpha` despite their output clips advertising only RGBA. Accepting that request with an Alpha-sized buffer caused a plausible memory-safety regression; rejecting it prevented those effects from rendering.

The R09.2 compatibility profile restores the previous host contract for plugin identifiers beginning `eu.gmic.`. Before `setHost`, the native host advertises only RGBA components and no tiles. The profile requires every declared clip to support RGBA, forces RGBA float32 image buffers, and does not invoke `GetClipPreferences` for these effects. A plugin with an incompatible declared clip is rejected before rendering. The pull engine still executes the graph normally, but its OFX kernel observes `supports_tiles=false` and requests the complete frame once, using the existing full-frame cache to serve downstream regions.

Other OFX plugin identifiers keep the R09.1 strict component negotiation and tile handling unchanged. This is a compatibility profile for a plugin family, not a general relaxation of format checks. The native G'MIC DLL has not been executed in the authoring environment; the fixture named `eu.gmic.Sierpinski5Triangle` imitates the specific incompatible preference request, and no implication of vendor-plugin compatibility is made. Persistent OFX instances, wider image/component compatibility and process isolation remain future work.

## Required OFX host properties — CC-OFX-HOST-PROPERTIES-R12.2

The supplied Natron 2.6 OpenFX Support library validates mandatory OFX host property names during `OfxActionLoad`. The ComposeCraft C host now declares the relevant properties, including contexts, app/API version, the two-dimensional page row/column property, fielding/frame-rate capability and animation/custom interaction capability flags. Feature values are conservative, reflecting the current implementation, rather than copying Natron's supported values blindly. The parameter count is bounded to the current 128-entry table.

Natron 2.6 itself compiles out the `OfxVegasKeyframeSuite` fetch branch (`HostSupport/src/ofxhImageEffect.cpp`) while its plugin Support Library requests this suite as optional. Consequently, the failure report now clearly labels the last unavailable suite request as potentially optional; the plugin's returned error status is not proof the optional suite caused the error. Do not add a fake table of function pointers for this suite just to let plugins pass initialization.

The R12.2 C validation fixture passes without this suite, including with ASan/UBSan. Real `CImg.ofx` has not been tested and may still need other genuinely implemented capabilities. This is a host property contract fix, not a claim of broad third-party OFX compatibility.

## Arena descriptor interoperability — CC-OFX-ARENA-COMPAT-R12.3

The operator's `net.fxarena.openfx.Morphology` returns status 4 at `OfxActionDescribe`, with the last unavailable suite request `OfxHWndInteractSuite v1`. The latter is optional in the supplied Natron 2.6 OpenFX Support library, so an unavailable suite alone cannot establish the root cause. The Arena source describes Filter and General contexts, float pixels, non-tiled processing and a safe render-threading declaration. Its OpenFX Support wrapper expects standard descriptor defaults before invoking the effect-specific `describe` method.

The C host now provides the standard descriptor values for labels, grouping, plugin frame threading, single-instance semantics, render thread-safety, overlay interact pointer, sequential-render and field-render flags, and the OFX default tile/multi-resolution flags. Plugins may override the defaults during their describe action. Message Suite V2 is exposed with real persistent-message and clear operations; V1 is still available. MultiThreadSuite executes each requested callback index exactly once in a serial schedule and advertises one CPU. These changes do not change native plugin loading, image buffer formats, the working G'MIC RGBA compatibility profile or the pull/ROI engine.

When Describe fails, the error includes the last unknown property name fetched from either host or effect properties, if applicable. Such a read may itself have been an optional probe. The report also keeps the last unavailable suite separately and marks it as potentially optional. This should help diagnose a repeated failure without inventing support for unsupported extension suites.

Ten native fixtures passed under GCC with AddressSanitizer and UndefinedBehaviorSanitizer; two were added to check standard descriptor values, Message V2, complete serial multiThread dispatch and missing-property diagnostics. The tests use independently authored fixture logic based on interface usage observed in the supplied Arena sources. Third-party GPL-licensed Arena source files are not copied into ComposeCraft. Native Windows DLL behavior and Rust workspace compilation remain unverified.

## Arena rendering and image metadata (CC-OFX-ARENA-RENDER-GUARD-R12.5)

Arena Swirl progressed to `OfxImageEffectActionRender` on R12.4 but returned OFX status 4. The Natron 2.6 OpenFX Support Library's `ImageBase` constructor requires `OfxImagePropUniqueIdentifier`; ComposeCraft had omitted it from both Source and Output image property sets. The host now provides a per-render/clip image identifier and unity image render scale. This fixes a concrete host contract violation without changing the RGBA/ROI pipeline or G'MIC's compatibility mode. An OFX native fixture reproduces the status-4 failure before the property is added and passes afterwards. Real Arena DLL rendering remains unverified until tested on Windows.

To reduce diagnostic flooding from failed OFX nodes, Viewer suppresses repeated evaluation of the same failed dependency key. If the connected node changes during slider dragging, it waits for a 220 ms quiet period before retrying. Successful interactive rendering is not delayed. Manual Refresh forces a fresh attempt.

## OFX sequence render contract (CC-OFX-SEQUENCE-CONTRACT-R12.6)

Some OpenFX Support plugins require the boolean integer `kOfxPropIsInteractive` in `OfxImageEffectActionBeginSequenceRender` and `OfxImageEffectActionEndSequenceRender`. They can return `kOfxStatErrMissingHostFeature` before calling their own pixel render routine if the host omits it. ComposeCraft passes this value as `0` for offline CPU evaluation along with the existing frame range/step/scale and the sequential/interactive render status flags.

The host now distinguishes BeginSequenceRender, Render, and EndSequenceRender failures in the returned error string. Missing action properties and persistent plugin messages are diagnostic clues, not proof of causality. The native sequence fixtures pass and previous fixtures remain green; validating the actual Arena Swirl DLL on Windows is still required.

## R12.7 — Render quality arguments

Natron 2.6 supplies OpenFX 1.4 `OfxImageEffectPropRenderQualityDraft=0` and the optional Vegas `OfxImageEffectPropRenderQuality` string (empty for the default Best quality) in Render action arguments. The present native host now provides the same values without advertising a draft renderer. A native fixture checks those arguments. Arena Swirl previously reported the Vegas name as the last missing property while returning status 4, but this property is optional in the OpenFX Support implementation, so further Windows testing is still required.

## Browser and host compatibility — R12.9

The OpenFX catalog now retains the tree/search in the left pane and shows Inspect and Create results in a right-hand scrolling pane. Clicking an effect name creates a node; Inspect remains read-only. Standard parameter descriptors initialize `OfxParamPropHint` to an empty string. Project extent and related instance properties are set before `OfxActionCreateInstance`. Status 5 in `DescribeInContext` means unsupported context and is not treated as proof of a missing host suite. See `docs/progress/2026-11-23-ofx-browser-host-r12-9.md`.

## R12.12: recent native OFX suite calls in render failures

On an OFX Render failure the host reports recent successful or failed clip image acquisitions, releases, RoD reads and numeric parameter requests. Status codes belong to the individual suite call; the OFX action's final status can be unrelated. The last missing property or suite is a diagnostic clue, not a proven reason for `kOfxStatErrMissingHostFeature`. Pixel buffers are already RGBA float32 at the core boundary, and the host negotiates supported component layouts. Third-party Arena Swirl rendering must be rechecked on Windows with its installed DLLs before claiming compatibility.

## R12.13: immediate image-property access reporting

The operator observed a native Arena Swirl Render returning `kOfxStatErrMissingHostFeature` (status 4), but the prior host trace showed `clipGetImage Source=0` (successful input acquisition) and no `clipGetImage Output`. The generic `OfxImageEffectPropRenderPlanes` missing-action-property message remains an optional probe, not a confirmed cause. The Image Effect C++ support layer can query image properties between these two clip calls and may abort before releasing the Source image. Previously, some image-property diagnostics were only copied into the host on `clipReleaseImage`.

For images supplied by `clipGetImage`, the OFX Property suite now records the most recent read and last failing read immediately; failed returns include the requested property name, type, index and status. When a plug-in returns a failed Render status, the resulting ComposeCraft error includes `image property failure` and `image last read` when available. A failed read can itself be an optional query, so none of these traces alone proves root cause.

A native regression reproduces `clipGetImage Source=0`, unsuccessful image property lookup, a Render status of 4, and no Output image acquisition. Native GCC fixture checks pass 22/22 with ASan/UBSan. The change is diagnostic only: running the actual Arena Swirl in Windows is necessary to identify and fix the underlying host contract mismatch.

## R12.14 — Image ownership and chronological property access

`clipGetImage` results are owned by the host until `clipReleaseImage`. Every live returned image handle is tracked; a plug-in can release it through the OFX Image Effect Suite, and the host releases remaining handles when its action sequence ends or is abandoned. This avoids unbounded leaked buffers if a C++ plug-in throws before its image wrapper is fully constructed. Image property calls are now recorded chronologically with the first/last failing read and returned status. The native error buffer transferred to Rust is 4096 bytes.

The reported `Source.OfxPropMatrix3x3 double[0] status=3` is an unknown-property reply. It is not among standard required properties in the published OpenFX `ImageBase` constructor. The reason that Arena Swirl returns status 4 is still unconfirmed, so this revision does not return a made-up image transform or silently change OFX responses.

## R12.18 descriptor forwarding

Native host exports the ordered choice option strings and optional display-order indices from `OfxParamPropChoiceOption` and `OfxParamPropChoiceOrder`; it also exposes group parent and page children from `OfxParamPropParent` and `OfxParamPropPageChild`. Rust `describe` serializes these alongside the parameter type and default value. GUI code uses this metadata to display an integer-backed dropdown and nested Page/Group presentation. The core graph stores stable metadata, separate from actual parameter values. The host's OFX render buffer contract and plugin lifecycle are not changed. Future work includes dynamic menus and OpenFX 1.5 StrChoice values.
