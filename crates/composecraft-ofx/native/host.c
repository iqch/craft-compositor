#include "host_internal.h"
#include <math.h>

extern int nfx_set_parameter_override(NfxHost *host, const char *name, const double *numbers, int count, const char *text);
extern int nfx_parameter_count(NfxHost *host);
extern const char *nfx_parameter_name(NfxHost *host, int index);
extern const char *nfx_parameter_type(NfxHost *host, int index);
extern int nfx_parameter_choice_count(NfxHost *host, int index);
extern const char *nfx_parameter_choice_option(NfxHost *host, int index, int option);
extern int nfx_parameter_choice_order(NfxHost *host, int index, int option);
extern const char *nfx_parameter_parent(NfxHost *host, int index);
extern int nfx_parameter_page_child_count(NfxHost *host, int index);
extern const char *nfx_parameter_page_child(NfxHost *host, int index, int child);

static const void *nfx_fetch_suite(OfxPropertySetHandle properties, const char *name, int version) {
    if (!name) return NULL;
    if (version == 1) {
        if (strcmp(name, kOfxPropertySuite) == 0) return &nfx_property_suite;
        if (strcmp(name, kOfxImageEffectSuite) == 0) return &nfx_image_suite;
        if (strcmp(name, kOfxParameterSuite) == 0) return &nfx_param_suite;
        if (strcmp(name, kOfxMemorySuite) == 0) return &nfx_memory_suite;
        if (strcmp(name, kOfxMultiThreadSuite) == 0) return &nfx_thread_suite;
        if (strcmp(name, kOfxMessageSuite) == 0) return &nfx_message_suite;
        if (strcmp(name, kOfxProgressSuite) == 0) return &nfx_progress_suite;
        if (strcmp(name, kOfxTimeLineSuite) == 0) return &nfx_timeline_suite;
    }
    if (version == 2 && strcmp(name, kOfxMessageSuite) == 0) return &nfx_message_suite_v2;
    if (properties) {
        NfxProps *host_properties = (NfxProps *)properties;
        if (host_properties->magic == NFX_MAGIC) {
            NfxHost *host = (NfxHost *)((char *)host_properties - offsetof(NfxHost, host_props));
            snprintf(host->missing_suite, sizeof(host->missing_suite), "%s", name);
            host->missing_suite_version = version;
            if (host->render_suite_trace[0]) {
                char detail[176];
                snprintf(detail, sizeof(detail), "fetchSuite unavailable %.110s v%d", name, version);
                nfx_trace_render(host, detail, kOfxStatErrMissingHostFeature);
            }
        }
    }
    return NULL;
}

void nfx_set_error(NfxHost *host, const char *message) {
    if (!host) return;
    snprintf(host->error, sizeof(host->error), "%s", message ? message : "unknown OpenFX failure");
}

void nfx_trace_render(NfxHost *host, const char *operation, int status) {
    if (!host || !operation) return;
    size_t used = strlen(host->render_suite_trace);
    if (used >= sizeof(host->render_suite_trace) - 96) return;
    snprintf(host->render_suite_trace + used, sizeof(host->render_suite_trace) - used, "%s%s=%d", used ? "; " : "", operation, status);
}

static void nfx_string(NfxProps *props, const char *key, int index, const char *value) {
    nfx_props_set(props, key, 1, index, &value);
}
static void nfx_integer(NfxProps *props, const char *key, int index, int value) {
    nfx_props_set(props, key, 3, index, &value);
}
static void nfx_real(NfxProps *props, const char *key, int index, double value) {
    nfx_props_set(props, key, 2, index, &value);
}

const char *nfx_component_name(int channels) {
    if (channels == 3) return kOfxImageComponentRGB;
    if (channels == 1) return kOfxImageComponentAlpha;
    if (channels == 0) return kOfxImageComponentNone;
    return kOfxImageComponentRGBA;
}

static int nfx_component_channels(const char *name) {
    if (!name) return 0;
    if (strcmp(name, kOfxImageComponentRGBA) == 0) return 4;
    if (strcmp(name, kOfxImageComponentRGB) == 0) return 3;
    if (strcmp(name, kOfxImageComponentAlpha) == 0) return 1;
    return 0;
}

static int nfx_clip_supports(const NfxClip *clip, int channels) {
    int count = nfx_props_count(&clip->props, kOfxImageEffectPropSupportedComponents);
    for (int i = 0; i < count; ++i) {
        const char *candidate = NULL;
        if (nfx_props_get(&clip->props, kOfxImageEffectPropSupportedComponents, 1, i, &candidate) == kOfxStatOK && nfx_component_channels(candidate) == channels) return 1;
    }
    return 0;
}

static int nfx_host_supports_components(const NfxHost *host, int channels) {
    int count = nfx_props_count(&host->host_props, kOfxImageEffectPropSupportedComponents);
    for (int i = 0; i < count; ++i) {
        const char *candidate = NULL;
        if (nfx_props_get(&host->host_props, kOfxImageEffectPropSupportedComponents, 1, i, &candidate) == kOfxStatOK && nfx_component_channels(candidate) == channels) return 1;
    }
    return 0;
}

static int nfx_legacy_gmic_rgba(const NfxHost *host) {
	const char *identifier = host && host->plugin ? host->plugin->pluginIdentifier : NULL;
	return identifier && strncmp(identifier, "eu.gmic.", 8) == 0;
}

static int nfx_preferred_components(const NfxClip *clip) {
    for (int i = 0; i < 3; ++i) {
        const int channels[] = {4, 3, 1};
        if (nfx_clip_supports(clip, channels[i])) return channels[i];
    }
    return 0;
}

void nfx_init_defaults(NfxHost *host) {
    nfx_props_init(&host->host_props);
    nfx_props_init(&host->effect_props);
    nfx_props_init(&host->parameters.props);
    nfx_props_declare(&host->effect_props, kOfxImageEffectPropSupportedContexts, 1);
    nfx_props_declare(&host->effect_props, kOfxImageEffectPropSupportedPixelDepths, 1);
    nfx_props_declare(&host->effect_props, kOfxImageEffectPropClipPreferencesSlaveParam, 1);
    nfx_props_declare(&host->parameters.props, kOfxPluginPropParamPageOrder, 1);
    host->parameters.host = host;
    host->interface.host = (OfxPropertySetHandle)&host->host_props;
    host->interface.fetchSuite = nfx_fetch_suite;
    nfx_string(&host->host_props, kOfxPropType, 0, kOfxTypeImageEffectHost);
    nfx_string(&host->host_props, kOfxPropName, 0, "ComposeCraft");
    nfx_string(&host->host_props, kOfxPropLabel, 0, "ComposeCraft");
    nfx_integer(&host->host_props, kOfxPropAPIVersion, 0, 1);
    nfx_integer(&host->host_props, kOfxPropAPIVersion, 1, 4);
    nfx_integer(&host->host_props, kOfxPropVersion, 0, 0);
    nfx_integer(&host->host_props, kOfxPropVersion, 1, 3);
    nfx_integer(&host->host_props, kOfxPropVersion, 2, 0);
    nfx_string(&host->host_props, kOfxPropVersionLabel, 0, "ComposeCraft 0.3");
    nfx_integer(&host->host_props, kOfxImageEffectHostPropIsBackground, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSupportsMultiResolution, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSupportsTiles, 0, 1);
    nfx_integer(&host->host_props, kOfxImageEffectPropSupportsOverlays, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropRenderQualityDraft, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropTemporalClipAccess, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSupportsMultipleClipDepths, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSupportsMultipleClipPARs, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSetableFrameRate, 0, 0);
    nfx_integer(&host->host_props, kOfxImageEffectPropSetableFielding, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropSupportsStringAnimation, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropSupportsCustomInteract, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropSupportsChoiceAnimation, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropSupportsBooleanAnimation, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropSupportsCustomAnimation, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropMaxParameters, 0, 128);
    nfx_integer(&host->host_props, kOfxParamHostPropMaxPages, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropPageRowColumnCount, 0, 0);
    nfx_integer(&host->host_props, kOfxParamHostPropPageRowColumnCount, 1, 0);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedComponents, 0, kOfxImageComponentRGBA);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedComponents, 1, kOfxImageComponentRGB);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedComponents, 2, kOfxImageComponentAlpha);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedPixelDepths, 0, kOfxBitDepthFloat);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedContexts, 0, kOfxImageEffectContextFilter);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedContexts, 1, kOfxImageEffectContextGeneral);
    nfx_string(&host->host_props, kOfxImageEffectPropSupportedContexts, 2, kOfxImageEffectContextGenerator);
    nfx_string(&host->effect_props, kOfxPropLabel, 0, "");
    nfx_string(&host->effect_props, kOfxPropShortLabel, 0, "");
    nfx_string(&host->effect_props, kOfxPropLongLabel, 0, "");
    nfx_string(&host->effect_props, kOfxImageEffectPluginPropGrouping, 0, "");
    nfx_string(&host->effect_props, kOfxPluginPropFilePath, 0, "");
    nfx_string(&host->effect_props, kOfxImageEffectPluginRenderThreadSafety, 0, kOfxImageEffectRenderInstanceSafe);
    nfx_integer(&host->effect_props, kOfxImageEffectPluginPropSingleInstance, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPluginPropHostFrameThreading, 0, 1);
    nfx_integer(&host->effect_props, kOfxImageEffectInstancePropSequentialRender, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropRenderQualityDraft, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPluginPropFieldRenderTwiceAlways, 0, 1);
    nfx_integer(&host->effect_props, kOfxImageEffectPropTemporalClipAccess, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropSupportsMultipleClipDepths, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropSupportsMultipleClipPARs, 0, 0);
    void *empty_interact = NULL;
    nfx_props_set(&host->effect_props, kOfxImageEffectPluginPropOverlayInteractV1, 4, 0, &empty_interact);
    nfx_string(&host->effect_props, kOfxPropType, 0, kOfxTypeImageEffect);
    nfx_string(&host->effect_props, kOfxImageEffectPropPixelDepth, 0, kOfxBitDepthFloat);
    nfx_string(&host->effect_props, kOfxImageEffectPropComponents, 0, kOfxImageComponentRGBA);
    nfx_string(&host->effect_props, kOfxImageEffectPropPreMultiplication, 0, kOfxImagePreMultiplied);
    nfx_real(&host->effect_props, kOfxImagePropPixelAspectRatio, 0, 1.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropRenderScale, 0, 1.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropRenderScale, 1, 1.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropFrameRate, 0, 24.0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropSupportsTiles, 0, 1);
    nfx_integer(&host->effect_props, kOfxImageEffectPropSupportsMultiResolution, 0, 1);
}

void nfx_update_frame_properties(NfxHost *host) {
    nfx_real(&host->effect_props, kOfxPropTime, 0, host->time);
    nfx_real(&host->effect_props, kOfxImageEffectPropFrameRange, 0, 1.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropFrameRange, 1, 100.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectSize, 0, (double)host->width);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectSize, 1, (double)host->height);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectOffset, 0, 0.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectOffset, 1, 0.0);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectExtent, 0, (double)host->width);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectExtent, 1, (double)host->height);
    nfx_real(&host->effect_props, kOfxImageEffectPropProjectPixelAspectRatio, 0, 1.0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropRenderWindow, 0, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropRenderWindow, 1, 0);
    nfx_integer(&host->effect_props, kOfxImageEffectPropRenderWindow, 2, host->width);
    nfx_integer(&host->effect_props, kOfxImageEffectPropRenderWindow, 3, host->height);
    for (int i = 0; i < host->clips_count; ++i) {
        NfxClip *clip = &host->clips[i];
        int connected = clip->output || (clip->index >= 0 && clip->index < host->input_count && host->inputs && host->inputs[clip->index].x2 > host->inputs[clip->index].x1 && host->inputs[clip->index].y2 > host->inputs[clip->index].y1);
        nfx_integer(&clip->props, kOfxImageClipPropConnected, 0, connected);
        nfx_string(&clip->props, kOfxImageEffectPropPixelDepth, 0, kOfxBitDepthFloat);
        nfx_string(&clip->props, kOfxImageEffectPropComponents, 0, nfx_component_name(clip->components));
        nfx_string(&clip->props, kOfxImageEffectPropPreMultiplication, 0, clip->components == 4 ? kOfxImagePreMultiplied : kOfxImageOpaque);
        nfx_real(&clip->props, kOfxImagePropPixelAspectRatio, 0, 1.0);
    }
}

static int nfx_call(NfxHost *host, const char *action, NfxProps *args, NfxProps *result) {
    if (!host->plugin || !host->plugin->mainEntry) return kOfxStatErrBadHandle;
    return host->plugin->mainEntry(action, host, (OfxPropertySetHandle)args, (OfxPropertySetHandle)result);
}

static int nfx_success(int status) {
    return status == kOfxStatOK || status == kOfxStatReplyDefault;
}

static void nfx_clear_context_description(NfxHost *host, const NfxProps *base_effect, const NfxProps *base_parameters) {
    for (int i = 0; i < host->clips_count; ++i) nfx_props_clear(&host->clips[i].props);
    for (int i = 0; i < host->parameters.count; ++i) {
        nfx_props_clear(&host->parameters.params[i].props);
        free(host->parameters.params[i].text);
    }
    memset(host->clips, 0, sizeof(host->clips));
    memset(host->parameters.params, 0, sizeof(host->parameters.params));
    host->clips_count = 0;
    host->input_count = 0;
    host->parameters.count = 0;
    nfx_props_clear(&host->effect_props);
    nfx_props_clone(&host->effect_props, base_effect);
    nfx_props_clear(&host->parameters.props);
    nfx_props_clone(&host->parameters.props, base_parameters);
}

static void nfx_describe_context_issue(const NfxHost *host, char *destination, size_t capacity) {
    for (int i = host->parameters.count - 1; i >= 0; --i) {
        const NfxParam *param = &host->parameters.params[i];
        if (param->props.last_missing_property[0]) {
            snprintf(destination, capacity, "parameter %s missing %s", param->name, param->props.last_missing_property);
            return;
        }
    }
    for (int i = host->clips_count - 1; i >= 0; --i) {
        const NfxClip *clip = &host->clips[i];
        if (clip->props.last_missing_property[0]) {
            snprintf(destination, capacity, "clip %s missing %s", clip->name, clip->props.last_missing_property);
            return;
        }
    }
    if (host->parameters.props.last_missing_property[0]) {
        snprintf(destination, capacity, "parameter set missing %s", host->parameters.props.last_missing_property);
        return;
    }
    if (host->effect_props.last_missing_property[0]) {
        snprintf(destination, capacity, "effect descriptor missing %s", host->effect_props.last_missing_property);
        return;
    }
    if (host->host_props.last_missing_property[0]) {
        snprintf(destination, capacity, "host missing %s", host->host_props.last_missing_property);
        return;
    }
    if (capacity) destination[0] = 0;
}

void *composecraft_ofx_host_create(void) {
    NfxHost *host = calloc(1, sizeof(*host));
    if (!host) return NULL;
    nfx_init_defaults(host);
    return host;
}

int composecraft_ofx_host_initialize(void *handle, const OfxPlugin *plugin, int width, int height, char *error, size_t capacity) {
    NfxHost *host = handle;
    if (!host || !plugin || !plugin->setHost || !plugin->mainEntry || width <= 0 || height <= 0) return 0;
    host->plugin = plugin;
    host->width = width;
    host->height = height;
    if (nfx_legacy_gmic_rgba(host)) {
        nfx_property_suite.propReset((OfxPropertySetHandle)&host->host_props, kOfxImageEffectPropSupportedComponents);
        nfx_string(&host->host_props, kOfxImageEffectPropSupportedComponents, 0, kOfxImageComponentRGBA);
        nfx_integer(&host->host_props, kOfxImageEffectPropSupportsTiles, 0, 0);
    }
    plugin->setHost(&host->interface);
    const char *stage = kOfxActionLoad;
    int status = nfx_call(host, stage, NULL, NULL);
    if (!nfx_success(status)) goto failure;
    host->loaded = 1;
    stage = kOfxActionDescribe;
    status = nfx_call(host, stage, NULL, NULL);
    if (!nfx_success(status)) goto failure;
    const char *preferred[] = { kOfxImageEffectContextFilter, kOfxImageEffectContextGeneral, kOfxImageEffectContextGenerator };
    NfxProps base_effect;
    NfxProps base_parameters;
    nfx_props_clone(&base_effect, &host->effect_props);
    nfx_props_clone(&base_parameters, &host->parameters.props);
    char context_report[640] = {0};
    int matching = 0;
    int described = 0;
    stage = kOfxImageEffectActionDescribeInContext;
    for (int i = 0; i < 3; ++i) {
        const char *candidate = preferred[i];
        int declared = 0;
        int effect_contexts = nfx_props_count(&base_effect, kOfxImageEffectPropSupportedContexts);
        int host_contexts = nfx_props_count(&host->host_props, kOfxImageEffectPropSupportedContexts);
        for (int j = 0; j < effect_contexts; ++j) {
            const char *name = NULL;
            if (nfx_props_get(&base_effect, kOfxImageEffectPropSupportedContexts, 1, j, &name) == kOfxStatOK && strcmp(name, candidate) == 0) declared = 1;
        }
        if (!declared) continue;
        int available = 0;
        for (int j = 0; j < host_contexts; ++j) {
            const char *name = NULL;
            if (nfx_props_get(&host->host_props, kOfxImageEffectPropSupportedContexts, 1, j, &name) == kOfxStatOK && strcmp(name, candidate) == 0) available = 1;
        }
        if (!available) continue;
        if (matching++) nfx_clear_context_description(host, &base_effect, &base_parameters);
        host->host_props.last_missing_property[0] = 0;
        snprintf(host->context, sizeof(host->context), "%s", candidate);
        nfx_string(&host->effect_props, kOfxImageEffectPropContext, 0, candidate);
        NfxProps arguments;
        nfx_props_init(&arguments);
        nfx_string(&arguments, kOfxImageEffectPropContext, 0, candidate);
        status = nfx_call(host, stage, &arguments, NULL);
        nfx_props_clear(&arguments);
        if (nfx_success(status)) { described = 1; break; }
        char issue[210] = {0};
        nfx_describe_context_issue(host, issue, sizeof(issue));
        size_t used = strlen(context_report);
        if (used < sizeof(context_report)) snprintf(context_report + used, sizeof(context_report) - used, "%s%s: status %d%s%s", used ? "; " : "", candidate, status, issue[0] ? ", " : "", issue);
        if (status != kOfxStatErrMissingHostFeature && status != kOfxStatErrUnsupported) break;
    }
    nfx_props_clear(&base_effect);
    nfx_props_clear(&base_parameters);
    if (!matching) { stage = "selecting a supported effect context"; status = kOfxStatErrUnsupported; goto failure; }
    if (!described) {
        snprintf(host->error, sizeof(host->error), "OpenFX initialization failed at %s (status %d); attempted contexts: %s", stage, status, context_report);
        if (error && capacity) snprintf(error, capacity, "%s", host->error);
        return 0;
    }
    if (nfx_legacy_gmic_rgba(host)) nfx_integer(&host->effect_props, kOfxImageEffectPropSupportsTiles, 0, 0);
    stage = "validating floating-point pixel depth";
    int supported_depths = nfx_props_count(&host->effect_props, kOfxImageEffectPropSupportedPixelDepths);
    if (supported_depths > 0) {
        int supports_float = 0;
        for (int i = 0; i < supported_depths; ++i) {
            const char *depth = NULL;
            if (nfx_props_get(&host->effect_props, kOfxImageEffectPropSupportedPixelDepths, 1, i, &depth) == kOfxStatOK && strcmp(depth, kOfxBitDepthFloat) == 0) supports_float = 1;
        }
        if (!supports_float) { status = kOfxStatErrUnsupported; goto failure; }
    }
    stage = "validating supported image components";
    for (int i = 0; i < host->clips_count; ++i) {
        NfxClip *clip = &host->clips[i];
        clip->components = nfx_legacy_gmic_rgba(host) ? (nfx_clip_supports(clip, 4) ? 4 : 0) : nfx_preferred_components(clip);
        if (!clip->components) { status = kOfxStatErrUnsupported; goto failure; }
        nfx_string(&clip->props, kOfxImageEffectPropComponents, 0, nfx_component_name(clip->components));
        nfx_string(&clip->props, kOfxImageEffectPropPreMultiplication, 0, clip->components == 4 ? kOfxImagePreMultiplied : kOfxImageOpaque);
    }
    nfx_string(&host->effect_props, kOfxPropType, 0, kOfxTypeImageEffectInstance);
    for (int i = 0; i < host->parameters.count; ++i) nfx_string(&host->parameters.params[i].props, kOfxPropType, 0, kOfxTypeParameterInstance);
    nfx_update_frame_properties(host);
    stage = kOfxActionCreateInstance;
    status = nfx_call(host, stage, NULL, NULL);
    if (!nfx_success(status)) goto failure;
    host->created = 1;
    nfx_update_frame_properties(host);
    return 1;
failure:
    const char *meaning = status == kOfxStatErrMissingHostFeature ? "missing host feature" : status == kOfxStatErrUnsupported ? "unsupported operation or format" : "plugin returned an error";
    snprintf(host->error, sizeof(host->error), "OpenFX initialization failed at %s (status %d: %s)", stage, status, meaning);
    size_t offset = strlen(host->error);
    if (host->effect_props.last_missing_property[0] && offset < sizeof(host->error)) {
        snprintf(host->error + offset, sizeof(host->error) - offset, "; last missing effect property: %s (%u requests, may be optional)", host->effect_props.last_missing_property, host->effect_props.missing_property_reads);
    }
    offset = strlen(host->error);
    if (host->host_props.last_missing_property[0] && offset < sizeof(host->error)) {
        snprintf(host->error + offset, sizeof(host->error) - offset, "; last missing host property: %s (%u requests, may be optional)", host->host_props.last_missing_property, host->host_props.missing_property_reads);
    }
    offset = strlen(host->error);
    if (host->missing_suite[0] && offset < sizeof(host->error)) {
        snprintf(host->error + offset, sizeof(host->error) - offset, "; last unavailable suite: %s v%d (possibly optional)", host->missing_suite, host->missing_suite_version);
    }
    offset = strlen(host->error);
    if (host->persistent_message[0] && offset < sizeof(host->error)) {
        snprintf(host->error + offset, sizeof(host->error) - offset, "; plugin message: %.200s", host->persistent_message);
    }
    if (error && capacity) snprintf(error, capacity, "%s", host->error);
    return 0;
}

int composecraft_ofx_host_set_parameter(void *handle, const char *name, const double *numbers, int count, const char *text) {
    NfxHost *host = handle;
    if (!host || !host->created) return 0;
    if (!nfx_set_parameter_override(host, name, numbers, count, text)) return 0;
    NfxProps arguments;
    nfx_props_init(&arguments);
    nfx_string(&arguments, kOfxPropType, 0, kOfxTypeParameter);
    nfx_string(&arguments, kOfxPropName, 0, name);
    nfx_string(&arguments, kOfxPropChangeReason, 0, kOfxChangeUserEdited);
    nfx_call(host, kOfxActionInstanceChanged, &arguments, NULL);
    nfx_props_clear(&arguments);
    return 1;
}

int composecraft_ofx_host_parameter_count(void *handle) { return nfx_parameter_count((NfxHost *)handle); }
const char *composecraft_ofx_host_parameter_name(void *handle, int index) { return nfx_parameter_name((NfxHost *)handle, index); }
const char *composecraft_ofx_host_parameter_type(void *handle, int index) { return nfx_parameter_type((NfxHost *)handle, index); }
int composecraft_ofx_host_parameter_choice_count(void *host, int index) { return nfx_parameter_choice_count((NfxHost *)host, index); }
const char *composecraft_ofx_host_parameter_choice_option(void *host, int index, int option) { return nfx_parameter_choice_option((NfxHost *)host, index, option); }
int composecraft_ofx_host_parameter_choice_order(void *host, int index, int option) { return nfx_parameter_choice_order((NfxHost *)host, index, option); }
const char *composecraft_ofx_host_parameter_parent(void *host, int index) { return nfx_parameter_parent((NfxHost *)host, index); }
int composecraft_ofx_host_parameter_page_child_count(void *host, int index) { return nfx_parameter_page_child_count((NfxHost *)host, index); }
const char *composecraft_ofx_host_parameter_page_child(void *host, int index, int child) { return nfx_parameter_page_child((NfxHost *)host, index, child); }

int composecraft_ofx_host_supports_tiles(void *handle) {
    NfxHost *host = handle;
    int value = 0;
    if (!host || !host->created || nfx_legacy_gmic_rgba(host)) return 0;
    return nfx_props_get(&host->effect_props, kOfxImageEffectPropSupportsTiles, 3, 0, &value) == kOfxStatOK && value != 0;
}

static int nfx_check_clip_preferences(NfxHost *host, char *error, size_t capacity) {
    if (nfx_legacy_gmic_rgba(host)) {
        for (int i = 0; i < host->clips_count; ++i) {
            NfxClip *clip = &host->clips[i];
            if (!nfx_clip_supports(clip, 4)) {
                if (error && capacity) snprintf(error, capacity, "OFX G'MIC RGBA compatibility requires clip %s to advertise RGBA", clip->name);
                return 0;
            }
            clip->components = 4;
            nfx_string(&clip->props, kOfxImageEffectPropComponents, 0, kOfxImageComponentRGBA);
            nfx_string(&clip->props, kOfxImageEffectPropPreMultiplication, 0, kOfxImagePreMultiplied);
        }
        return 1;
    }
    NfxProps output;
    nfx_props_init(&output);
    for (int i = 0; i < host->clips_count; ++i) {
        char name[192];
        const char *components = nfx_component_name(host->clips[i].components);
        const char *depth = kOfxBitDepthFloat;
        snprintf(name, sizeof(name), "OfxImageClipPropComponents_%s", host->clips[i].name);
        nfx_props_set(&output, name, 1, 0, &components);
        snprintf(name, sizeof(name), "OfxImageClipPropDepth_%s", host->clips[i].name);
        nfx_props_set(&output, name, 1, 0, &depth);
    }
    int status = nfx_call(host, kOfxImageEffectActionGetClipPreferences, NULL, &output);
    if (nfx_success(status)) {
        for (int i = 0; i < host->clips_count; ++i) {
            NfxClip *clip = &host->clips[i];
            char name[192];
            const char *value = NULL;
            snprintf(name, sizeof(name), "OfxImageClipPropComponents_%s", clip->name);
            if (nfx_props_get(&output, name, 1, 0, &value) != kOfxStatOK) value = NULL;
            int channels = nfx_component_channels(value);
            int disconnected = !clip->output && clip->index >= 0 && clip->index < host->input_count && host->inputs && (host->inputs[clip->index].x2 <= host->inputs[clip->index].x1 || host->inputs[clip->index].y2 <= host->inputs[clip->index].y1);
            int no_components = disconnected && value && strcmp(value, kOfxImageComponentNone) == 0;
            if (!no_components && (!channels || !nfx_host_supports_components(host, channels) || !nfx_clip_supports(clip, channels))) {
                const char *reason = channels && nfx_host_supports_components(host, channels) ? "not declared by the clip" : "not supported by the host";
                if (error && capacity) snprintf(error, capacity, "OFX clip %s requested unsupported components '%s' (%s)", clip->name, value ? value : "(missing)", reason);
                status = kOfxStatErrUnsupported;
                break;
            }
            snprintf(name, sizeof(name), "OfxImageClipPropDepth_%s", clip->name);
            const char *depth = NULL;
            if (nfx_props_get(&output, name, 1, 0, &depth) != kOfxStatOK || !depth || strcmp(depth, kOfxBitDepthFloat) != 0) {
                if (error && capacity) snprintf(error, capacity, "OFX clip %s requested unsupported pixel depth '%s'", clip->name, depth ? depth : "(missing)");
                status = kOfxStatErrUnsupported;
                break;
            }
            clip->components = channels;
            nfx_string(&clip->props, kOfxImageEffectPropComponents, 0, value);
            nfx_string(&clip->props, kOfxImageEffectPropPreMultiplication, 0, channels == 4 ? kOfxImagePreMultiplied : kOfxImageOpaque);
        }
    }
    if (!nfx_success(status) && error && capacity && !error[0]) snprintf(error, capacity, "OFX GetClipPreferences failed with status %d", status);
    nfx_props_clear(&output);
    return nfx_success(status);
}

static int nfx_pack_plane(const NfxImagePlane *source, int channels, NfxImagePlane *packed, float **allocation) {
    *packed = *source;
    *allocation = NULL;
    if (channels == 4 || !source->pixels) return 1;
    int width = source->x2 - source->x1;
    int height = source->y2 - source->y1;
    if (width <= 0 || height <= 0 || width > INT32_MAX / (4 * (int)sizeof(float)) || source->row_bytes < width * (int)(4 * sizeof(float))) return 0;
    size_t count = (size_t)width * (size_t)height;
    if (count > SIZE_MAX / (size_t)channels / sizeof(float)) return 0;
    float *pixels = calloc(count * (size_t)channels, sizeof(float));
    if (!pixels) return 0;
    for (int y = 0; y < height; ++y) {
        const float *source_row = (const float *)((const char *)source->pixels + (size_t)y * (size_t)source->row_bytes);
        float *packed_row = pixels + (size_t)y * (size_t)width * (size_t)channels;
        for (int x = 0; x < width; ++x) {
            const float *rgba = source_row + (size_t)x * 4;
            float *to = packed_row + (size_t)x * (size_t)channels;
            if (channels == 1) to[0] = rgba[3];
            if (channels == 3) { to[0] = rgba[0]; to[1] = rgba[1]; to[2] = rgba[2]; }
        }
    }
    packed->pixels = pixels;
    packed->row_bytes = width * channels * (int)sizeof(float);
    *allocation = pixels;
    return 1;
}

static void nfx_unpack_plane(const NfxImagePlane *packed, int channels, NfxImagePlane *destination) {
    if (channels == 4) return;
    int width = destination->x2 - destination->x1;
    int height = destination->y2 - destination->y1;
    for (int y = 0; y < height; ++y) {
        const float *source_row = (const float *)((const char *)packed->pixels + (size_t)y * (size_t)packed->row_bytes);
        float *destination_row = (float *)((char *)destination->pixels + (size_t)y * (size_t)destination->row_bytes);
        for (int x = 0; x < width; ++x) {
            const float *from = source_row + (size_t)x * (size_t)channels;
            float *rgba = destination_row + (size_t)x * 4;
            if (channels == 1) { rgba[0] = 0.0f; rgba[1] = 0.0f; rgba[2] = 0.0f; rgba[3] = from[0]; }
            if (channels == 3) { rgba[0] = from[0]; rgba[1] = from[1]; rgba[2] = from[2]; rgba[3] = 1.0f; }
        }
    }
}

static int nfx_check_frames_needed(NfxHost *host, double time, char *error, size_t capacity) {
    NfxProps arguments, result;
    nfx_props_init(&arguments);
    nfx_props_init(&result);
    nfx_real(&arguments, kOfxPropTime, 0, time);
    for (int i = 0; i < host->clips_count; ++i) {
        if (host->clips[i].output) continue;
        char name[192];
        snprintf(name, sizeof(name), "OfxImageClipPropFrameRange_%s", host->clips[i].name);
        nfx_real(&result, name, 0, time);
        nfx_real(&result, name, 1, time);
    }
    int status = nfx_call(host, kOfxImageEffectActionGetFramesNeeded, &arguments, &result);
    if (nfx_success(status)) {
        for (int i = 0; i < host->clips_count; ++i) {
            if (host->clips[i].output) continue;
            char name[192];
            snprintf(name, sizeof(name), "OfxImageClipPropFrameRange_%s", host->clips[i].name);
            int count = nfx_props_count(&result, name);
            if (count != 2) { status = kOfxStatErrUnsupported; break; }
            double first = time, last = time;
            if (nfx_props_get(&result, name, 2, 0, &first) != kOfxStatOK || nfx_props_get(&result, name, 2, 1, &last) != kOfxStatOK || first != time || last != time) {
                status = kOfxStatErrUnsupported;
                break;
            }
        }
    }
    if (!nfx_success(status) && error && capacity) snprintf(error, capacity, "OFX GetFramesNeeded requires unsupported temporal inputs or failed (%d)", status);
    nfx_props_clear(&arguments);
    nfx_props_clear(&result);
    return nfx_success(status);
}

int composecraft_ofx_host_input_rois(void *handle, NfxImagePlane *inputs, int count, double time, const int *window, int *regions, char *error, size_t capacity) {
    NfxHost *host = handle;
    if (!host || !host->created || !window || !regions || count < 0 || count > 31) return 0;
    host->inputs = inputs;
    host->input_count = count;
    host->time = time;
    nfx_update_frame_properties(host);
    if (!nfx_check_clip_preferences(host, error, capacity)) { host->inputs = NULL; host->input_count = 0; return 0; }
    NfxProps args, result;
    nfx_props_init(&args);
    nfx_props_init(&result);
    nfx_real(&args, kOfxPropTime, 0, time);
    nfx_real(&args, kOfxImageEffectPropRenderScale, 0, 1.0);
    nfx_real(&args, kOfxImageEffectPropRenderScale, 1, 1.0);
    for (int i = 0; i < 4; ++i) nfx_real(&args, kOfxImageEffectPropRegionOfInterest, i, (double)window[i]);
    for (int i = 0; i < host->clips_count; ++i) {
        NfxClip *clip = &host->clips[i];
        if (clip->output || clip->index < 0 || clip->index >= count) continue;
        char name[192];
        snprintf(name, sizeof(name), "OfxImageClipPropRoI_%s", clip->name);
        for (int axis = 0; axis < 4; ++axis) nfx_real(&result, name, axis, (double)window[axis]);
    }
    int status = nfx_call(host, kOfxImageEffectActionGetRegionsOfInterest, &args, &result);
    if (nfx_success(status)) {
        for (int i = 0; i < count; ++i) {
            for (int axis = 0; axis < 4; ++axis) regions[i * 4 + axis] = window[axis];
        }
        for (int i = 0; i < host->clips_count; ++i) {
            NfxClip *clip = &host->clips[i];
            if (clip->output || clip->index < 0 || clip->index >= count) continue;
            char name[192];
            snprintf(name, sizeof(name), "OfxImageClipPropRoI_%s", clip->name);
            for (int axis = 0; axis < 4; ++axis) {
                double value = (double)window[axis];
                if (nfx_props_get(&result, name, 2, axis, &value) != kOfxStatOK || !isfinite(value) || value < INT32_MIN || value > INT32_MAX) {
                    if (error && capacity) snprintf(error, capacity, "OFX input %s returned invalid RoI", clip->name);
                    status = kOfxStatFailed;
                    break;
                }
                regions[clip->index * 4 + axis] = axis < 2 ? (int)floor(value) : (int)ceil(value);
            }
            if (!nfx_success(status)) break;
        }
    }
    nfx_props_clear(&args);
    nfx_props_clear(&result);
    nfx_image_reclaim(host);
    host->inputs = NULL;
    host->input_count = 0;
    return nfx_success(status);
}

int composecraft_ofx_host_render_planes(void *handle, NfxImagePlane *inputs, int count, NfxImagePlane *output, const int *window, double time, char *error, size_t capacity) {
    NfxHost *host = handle;
    if (!host || !host->created || !output || !output->pixels || count < 0 || count > 31 || (count > 0 && !inputs) || !window) return 0;
    if (window[0] < output->x1 || window[1] < output->y1 || window[2] > output->x2 || window[3] > output->y2 || window[0] >= window[2] || window[1] >= window[3]) return 0;
    host->inputs = inputs;
    host->input_count = count;
    host->output = *output;
    host->time = time;
    host->image_generation++;
    nfx_update_frame_properties(host);
    int ok = 0;
    NfxImagePlane packed_inputs[31] = {{0}};
    NfxImagePlane packed_output = {0};
    float *owned_inputs[31] = {0};
    float *owned_output = NULL;
    NfxClip *output_clip = NULL;
    for (int i = 0; i < host->clips_count; ++i) if (host->clips[i].output) output_clip = &host->clips[i];
    if (!output_clip) { if (error && capacity) snprintf(error, capacity, "OFX plugin has no Output clip"); goto cleanup; }
    if (!nfx_check_clip_preferences(host, error, capacity)) goto cleanup;
    if (!nfx_check_frames_needed(host, time, error, capacity)) goto cleanup;
    for (int i = 0; i < count; ++i) packed_inputs[i] = inputs[i];
    for (int i = 0; i < host->clips_count; ++i) {
        NfxClip *clip = &host->clips[i];
        if (clip->output || clip->index < 0 || clip->index >= count) continue;
        if (!nfx_pack_plane(&inputs[clip->index], clip->components, &packed_inputs[clip->index], &owned_inputs[clip->index])) {
            if (error && capacity) snprintf(error, capacity, "OFX input %s conversion failed", clip->name);
            goto cleanup;
        }
    }
    if (!nfx_pack_plane(output, output_clip->components, &packed_output, &owned_output)) {
        if (error && capacity) snprintf(error, capacity, "OFX Output conversion failed");
        goto cleanup;
    }
    host->inputs = packed_inputs;
    host->output = packed_output;
    host->render_property_probe[0] = 0;
    host->render_suite_trace[0] = 0;
    host->render_image_last_read[0] = 0;
    host->render_image_last_failure[0] = 0;
    host->render_image_first_failure[0] = 0;
    host->render_image_access_history[0] = 0;
    host->render_image_failed_reads = 0;
    host->render_reclaimed_images = 0;
    host->missing_suite[0] = 0;
    host->host_props.missing_property_reads = 0;
    host->effect_props.missing_property_reads = 0;
    host->parameters.props.missing_property_reads = 0;
    for (int i = 0; i < host->clips_count; ++i) host->clips[i].props.missing_property_reads = 0;
    for (int i = 0; i < host->parameters.count; ++i) host->parameters.params[i].props.missing_property_reads = 0;
    NfxProps arguments;
    nfx_props_init(&arguments);
    nfx_real(&arguments, kOfxPropTime, 0, time);
    nfx_real(&arguments, kOfxImageEffectPropRenderScale, 0, 1.0);
    nfx_real(&arguments, kOfxImageEffectPropRenderScale, 1, 1.0);
    nfx_string(&arguments, kOfxImageEffectPropFieldToRender, 0, kOfxImageFieldNone);
    for (int i = 0; i < 4; i++) nfx_integer(&arguments, kOfxImageEffectPropRenderWindow, i, window[i]);
    nfx_integer(&arguments, kOfxImageEffectPropSequentialRenderStatus, 0, 0);
    nfx_integer(&arguments, kOfxImageEffectPropInteractiveRenderStatus, 0, 0);
    nfx_integer(&arguments, kOfxImageEffectPropRenderQualityDraft, 0, 0);
    nfx_string(&arguments, "OfxImageEffectPropRenderQuality", 0, "");
    NfxProps sequence;
    nfx_props_init(&sequence);
    nfx_real(&sequence, kOfxImageEffectPropFrameRange, 0, time);
    nfx_real(&sequence, kOfxImageEffectPropFrameRange, 1, time);
    nfx_real(&sequence, kOfxImageEffectPropFrameStep, 0, 1.0);
    nfx_real(&sequence, kOfxImageEffectPropRenderScale, 0, 1.0);
    nfx_real(&sequence, kOfxImageEffectPropRenderScale, 1, 1.0);
    nfx_integer(&sequence, kOfxPropIsInteractive, 0, 0);
    nfx_integer(&sequence, kOfxImageEffectPropSequentialRenderStatus, 0, 0);
    nfx_integer(&sequence, kOfxImageEffectPropInteractiveRenderStatus, 0, 0);
    int begin = nfx_call(host, kOfxImageEffectActionBeginSequenceRender, &sequence, NULL);
    int status = nfx_success(begin) ? nfx_call(host, kOfxImageEffectActionRender, &arguments, NULL) : begin;
    int end = nfx_success(begin) ? nfx_call(host, kOfxImageEffectActionEndSequenceRender, &sequence, NULL) : kOfxStatReplyDefault;
    host->render_reclaimed_images = nfx_image_reclaim(host);
    const char *failed_action = !nfx_success(begin) ? "BeginSequenceRender" : !nfx_success(status) ? "Render" : !nfx_success(end) ? "EndSequenceRender" : NULL;
    int failed_status = !nfx_success(begin) ? begin : !nfx_success(status) ? status : end;
    const char *missing_argument = !nfx_success(begin) || !nfx_success(end) ? sequence.last_missing_property : arguments.last_missing_property;
    char missing_argument_copy[160];
    snprintf(missing_argument_copy, sizeof(missing_argument_copy), "%s", missing_argument);
    nfx_props_clear(&arguments);
    nfx_props_clear(&sequence);
    if (failed_action) {
        if (error && capacity) {
            snprintf(error, capacity, "OFX %s returned status %d%s%s%s", failed_action, failed_status, missing_argument_copy[0] ? "; last missing action property: " : "", missing_argument_copy, missing_argument_copy[0] ? " (may be optional)" : "");
            size_t offset = strlen(error);
            if (host->render_suite_trace[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; host suite calls: %.350s", host->render_suite_trace);
            offset = strlen(error);
            if (host->render_image_last_failure[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; image property failure: %.210s (failed reads=%u)", host->render_image_last_failure, host->render_image_failed_reads);
            offset = strlen(error);
            if (host->render_image_first_failure[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; first image failure: %.180s", host->render_image_first_failure);
            offset = strlen(error);
            if (host->render_image_last_read[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; image last read: %.185s", host->render_image_last_read);
            offset = strlen(error);
            if (host->render_image_access_history[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; image access sequence: %.1850s", host->render_image_access_history);
            offset = strlen(error);
            if (host->missing_suite[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; unavailable suite: %.105s v%d (may be optional)", host->missing_suite, host->missing_suite_version);
            offset = strlen(error);
            if (host->render_reclaimed_images && offset < capacity) snprintf(error + offset, capacity - offset, "; unreleased images reclaimed=%u", host->render_reclaimed_images);
            offset = strlen(error);
            if (host->render_property_probe[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; image property probes: %.200s", host->render_property_probe);
            for (int i = 0; i < host->clips_count; ++i) {
                const NfxClip *clip = &host->clips[i];
                offset = strlen(error);
                if (clip->props.missing_property_reads && offset < capacity) snprintf(error + offset, capacity - offset, "; clip[%s] missing: %s (%u requests)", clip->name, clip->props.last_missing_property, clip->props.missing_property_reads);
            }
            for (int i = 0; i < host->parameters.count; ++i) {
                const NfxParam *param = &host->parameters.params[i];
                offset = strlen(error);
                if (param->props.missing_property_reads && offset < capacity) snprintf(error + offset, capacity - offset, "; parameter[%s] missing: %s (%u requests)", param->name, param->props.last_missing_property, param->props.missing_property_reads);
            }
            offset = strlen(error);
            if (host->effect_props.missing_property_reads && offset < capacity) snprintf(error + offset, capacity - offset, "; effect missing: %s (%u requests)", host->effect_props.last_missing_property, host->effect_props.missing_property_reads);
            offset = strlen(error);
            if (host->persistent_message[0] && offset < capacity) snprintf(error + offset, capacity - offset, "; plugin message: %.160s", host->persistent_message);
        }
        goto cleanup;
    }
    nfx_unpack_plane(&packed_output, output_clip->components, output);
    ok = 1;
cleanup:
    nfx_image_reclaim(host);
    for (int i = 0; i < count; ++i) free(owned_inputs[i]);
    free(owned_output);
    host->inputs = NULL;
    host->input_count = 0;
    memset(&host->output, 0, sizeof(host->output));
    return ok;
}

int composecraft_ofx_host_render(void *handle, float **inputs, int count, float *output, int width, int height, double time, char *error, size_t capacity) {
    if (!output || width <= 0 || height <= 0 || count < 0 || count > 31) return 0;
    NfxImagePlane planes[31] = {{0}};
    for (int i = 0; i < count; i++) planes[i] = (NfxImagePlane){ inputs ? inputs[i] : NULL, 0, 0, width, height, {0, 0, width, height}, width * (int)(4 * sizeof(float)) };
    NfxImagePlane destination = {output, 0, 0, width, height, {0, 0, width, height}, width * (int)(4 * sizeof(float))};
    int window[4] = {0, 0, width, height};
    return composecraft_ofx_host_render_planes(handle, planes, count, &destination, window, time, error, capacity);
}

int composecraft_ofx_host_output_rod(void *handle, NfxImagePlane *inputs, int count, double time, double *rect, char *error, size_t capacity) {
    NfxHost *host = handle;
    if (!host || !host->created || !rect || count < 0 || count > 31) return 0;
    host->inputs = inputs;
    host->input_count = count;
    host->output = (NfxImagePlane){NULL, 0, 0, host->width, host->height, {0, 0, host->width, host->height}, host->width * (int)(4 * sizeof(float))};
    host->time = time;
    nfx_update_frame_properties(host);
    if (!nfx_check_clip_preferences(host, error, capacity)) { host->inputs = NULL; host->input_count = 0; return 0; }
    NfxProps args, result;
    nfx_props_init(&args);
    nfx_props_init(&result);
    nfx_real(&args, kOfxPropTime, 0, time);
    nfx_real(&args, kOfxImageEffectPropRenderScale, 0, 1.0);
    nfx_real(&args, kOfxImageEffectPropRenderScale, 1, 1.0);
    int status = nfx_call(host, kOfxImageEffectActionGetRegionOfDefinition, &args, &result);
    rect[0] = 0.0;
    rect[1] = 0.0;
    rect[2] = host->width;
    rect[3] = host->height;
    if (status == kOfxStatOK) {
        for (int i = 0; i < 4; i++) {
            if (nfx_props_get(&result, kOfxImageEffectPropRegionOfDefinition, 2, i, &rect[i]) != kOfxStatOK) {
                if (error && capacity) snprintf(error, capacity, "OFX returned incomplete output RoD");
                status = kOfxStatFailed;
                break;
            }
        }
    }
    nfx_props_clear(&args);
    nfx_props_clear(&result);
    nfx_image_reclaim(host);
    host->inputs = NULL;
    host->input_count = 0;
    memset(&host->output, 0, sizeof(host->output));
    return nfx_success(status);
}

void composecraft_ofx_host_destroy(void *handle) {
    NfxHost *host = handle;
    if (!host) return;
    if (host->created) nfx_call(host, kOfxActionDestroyInstance, NULL, NULL);
    if (host->loaded) nfx_call(host, kOfxActionUnload, NULL, NULL);
    nfx_image_reclaim(host);
    for (int i = 0; i < host->clips_count; ++i) nfx_props_clear(&host->clips[i].props);
    for (int i = 0; i < host->parameters.count; ++i) {
        nfx_props_clear(&host->parameters.params[i].props);
        free(host->parameters.params[i].text);
    }
    nfx_props_clear(&host->host_props);
    nfx_props_clear(&host->effect_props);
    nfx_props_clear(&host->parameters.props);
    free(host);
}

int composecraft_ofx_host_input_count(void *handle) {
    NfxHost *host = handle;
    return host ? host->input_count : 0;
}

const char *composecraft_ofx_host_input_name(void *handle, int index) {
    NfxHost *host = handle;
    if (!host || index < 0) return NULL;
    for (int i = 0; i < host->clips_count; ++i) {
        if (!host->clips[i].output && host->clips[i].index == index) return host->clips[i].name;
    }
    return NULL;
}

const char *composecraft_ofx_host_context(void *handle) {
    NfxHost *host = handle;
    return host ? host->context : NULL;
}

extern int nfx_parameter_default_numbers(NfxHost *host, int index, double *values, int capacity);
extern const char *nfx_parameter_default_text(NfxHost *host, int index);
int composecraft_ofx_host_parameter_default_numbers(void *host, int index, double *values, int count) {
    return nfx_parameter_default_numbers(host, index, values, count);
}
const char *composecraft_ofx_host_parameter_default_text(void *host, int index) {
    return nfx_parameter_default_text(host, index);
}
