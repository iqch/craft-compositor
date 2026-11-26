#include "host_internal.h"
#include <math.h>

extern void *composecraft_ofx_host_create(void);
extern int composecraft_ofx_host_initialize(void *host, const OfxPlugin *plugin, int width, int height, char *error, size_t capacity);
extern int composecraft_ofx_host_set_parameter(void *host, const char *name, const double *values, int count, const char *text);
extern int composecraft_ofx_host_render(void *host, float **inputs, int count, float *output, int width, int height, double time, char *error, size_t capacity);
extern int composecraft_ofx_host_render_planes(void *host, NfxImagePlane *inputs, int count, NfxImagePlane *output, const int *window, double time, char *error, size_t capacity);
extern int composecraft_ofx_host_supports_tiles(void *host);
extern int composecraft_ofx_host_input_rois(void *host, NfxImagePlane *inputs, int count, double time, const int *window, int *regions, char *error, size_t capacity);
extern int composecraft_ofx_host_output_rod(void *host, NfxImagePlane *inputs, int count, double time, double *rect, char *error, size_t capacity);
extern void composecraft_ofx_host_destroy(void *host);
extern int composecraft_ofx_host_parameter_choice_count(void *host, int index);
extern const char *composecraft_ofx_host_parameter_choice_option(void *host, int index, int option);
extern int composecraft_ofx_host_parameter_choice_order(void *host, int index, int option);
extern int composecraft_ofx_host_parameter_page_child_count(void *host, int index);
extern const char *composecraft_ofx_host_parameter_page_child(void *host, int index, int child);
extern const char *composecraft_ofx_host_parameter_parent(void *host, int index);

static int fixture_gmic_preferences_calls;
static unsigned int fixture_threads_visited;
static unsigned int fixture_thread_calls;

static void fixture_multithread_callback(unsigned int index, unsigned int count, void *argument) {
    (void)argument;
    if (count == 3 && index < 3) fixture_threads_visited |= 1u << index;
    fixture_thread_calls++;
}


static OfxHost *fixture_host;
static const OfxPropertySuiteV1 *fixture_properties;
static const OfxImageEffectSuiteV1 *fixture_images;
static const OfxParameterSuiteV1 *fixture_parameters;

static void fixture_set_host(OfxHost *host) { fixture_host = host; }

static int fixture_required_host_properties(void) {
    if (!fixture_host) return 0;
    const OfxPropertySuiteV1 *suite = fixture_host->fetchSuite(fixture_host->host, kOfxPropertySuite, 1);
    if (!suite) return 0;
    const char *required_string[] = { kOfxPropType, kOfxPropName, kOfxPropLabel };
    const char *required_int[] = {
        kOfxImageEffectHostPropIsBackground, kOfxImageEffectPropSupportsOverlays,
        kOfxImageEffectPropSupportsMultiResolution, kOfxImageEffectPropSupportsTiles,
        kOfxImageEffectPropTemporalClipAccess, kOfxImageEffectPropSupportsMultipleClipDepths,
        kOfxImageEffectPropSupportsMultipleClipPARs, kOfxImageEffectPropSetableFrameRate,
        kOfxImageEffectPropSetableFielding, kOfxParamHostPropSupportsStringAnimation,
        kOfxParamHostPropSupportsCustomInteract, kOfxParamHostPropSupportsChoiceAnimation,
        kOfxParamHostPropSupportsBooleanAnimation, kOfxParamHostPropSupportsCustomAnimation,
        kOfxParamHostPropMaxParameters, kOfxParamHostPropMaxPages
    };
    for (size_t i = 0; i < sizeof(required_string) / sizeof(required_string[0]); ++i) {
        const char *value = NULL;
        if (suite->propGetString(fixture_host->host, required_string[i], 0, &value) != kOfxStatOK || !value) return 0;
    }
    for (size_t i = 0; i < sizeof(required_int) / sizeof(required_int[0]); ++i) {
        int value = 0;
        if (suite->propGetInt(fixture_host->host, required_int[i], 0, &value) != kOfxStatOK) return 0;
    }
    const char *types[] = {kOfxImageEffectPropSupportedComponents, kOfxImageEffectPropSupportedContexts};
    for (size_t i = 0; i < 2; ++i) {
        int count = 0;
        if (suite->propGetDimension(fixture_host->host, types[i], &count) != kOfxStatOK || count < 1) return 0;
    }
    int rows = 0;
    int columns = 0;
    if (suite->propGetInt(fixture_host->host, kOfxParamHostPropPageRowColumnCount, 0, &rows) != kOfxStatOK) return 0;
    if (suite->propGetInt(fixture_host->host, kOfxParamHostPropPageRowColumnCount, 1, &columns) != kOfxStatOK) return 0;
    int limit = 0;
    if (suite->propGetInt(fixture_host->host, kOfxParamHostPropMaxParameters, 0, &limit) != kOfxStatOK || limit != 128) return 0;
    int major = 0;
    int minor = 0;
    if (suite->propGetInt(fixture_host->host, kOfxPropAPIVersion, 0, &major) != kOfxStatOK || major != 1) return 0;
    if (suite->propGetInt(fixture_host->host, kOfxPropAPIVersion, 1, &minor) != kOfxStatOK || minor != 4) return 0;
    if (fixture_host->fetchSuite(fixture_host->host, "OfxVegasKeyframeSuite", 1)) return 0;
    return 1;
}

static int fixture_arena_descriptor_properties(const void *effect) {
    OfxPropertySetHandle properties = NULL;
    if (fixture_images->getPropertySet((OfxImageEffectHandle)effect, &properties) != kOfxStatOK) return 0;
    const char *strings[] = {
        kOfxPropLabel, kOfxPropShortLabel, kOfxPropLongLabel,
        kOfxImageEffectPluginPropGrouping, kOfxPluginPropFilePath,
        kOfxImageEffectPluginRenderThreadSafety
    };
    for (size_t i = 0; i < sizeof(strings) / sizeof(strings[0]); ++i) {
        const char *value = NULL;
        if (fixture_properties->propGetString(properties, strings[i], 0, &value) != kOfxStatOK || !value) return 0;
    }
    const char *safety = NULL;
    if (fixture_properties->propGetString(properties, kOfxImageEffectPluginRenderThreadSafety, 0, &safety) != kOfxStatOK || strcmp(safety, kOfxImageEffectRenderInstanceSafe) != 0) return 0;
    const char *integers[] = {
        kOfxImageEffectPluginPropSingleInstance, kOfxImageEffectPluginPropHostFrameThreading,
        kOfxImageEffectInstancePropSequentialRender, kOfxImageEffectPluginPropFieldRenderTwiceAlways,
        kOfxImageEffectPropTemporalClipAccess, kOfxImageEffectPropSupportsMultipleClipDepths,
        kOfxImageEffectPropSupportsMultipleClipPARs, kOfxImageEffectPropSupportsTiles,
        kOfxImageEffectPropSupportsMultiResolution
    };
    for (size_t i = 0; i < sizeof(integers) / sizeof(integers[0]); ++i) {
        int value = 0;
        if (fixture_properties->propGetInt(properties, integers[i], 0, &value) != kOfxStatOK) return 0;
    }
    void *interact = (void *)1;
    if (fixture_properties->propGetPointer(properties, kOfxImageEffectPluginPropOverlayInteractV1, 0, &interact) != kOfxStatOK || interact != NULL) return 0;
    const OfxMessageSuiteV2 *messages = fixture_host->fetchSuite(fixture_host->host, kOfxMessageSuite, 2);
    if (!messages || !messages->message || !messages->setPersistentMessage || !messages->clearPersistentMessage) return 0;
    if (messages->setPersistentMessage((void *)effect, kOfxMessageWarning, "arena", "%s %d", "Arena suite", 2) != kOfxStatOK) return 0;
    if (strcmp(((NfxHost *)effect)->persistent_message, "Arena suite 2") != 0) return 0;
    if (messages->clearPersistentMessage((void *)effect) != kOfxStatOK || ((NfxHost *)effect)->persistent_message[0]) return 0;
    const OfxMultiThreadSuiteV1 *threads = fixture_host->fetchSuite(fixture_host->host, kOfxMultiThreadSuite, 1);
    if (!threads) return 0;
    fixture_threads_visited = 0;
    fixture_thread_calls = 0;
    if (threads->multiThread(fixture_multithread_callback, 3, NULL) != kOfxStatOK) return 0;
    return fixture_thread_calls == 3 && fixture_threads_visited == 7;
}

static OfxStatus fixture_entry(const char *action, const void *effect, OfxPropertySetHandle arguments, OfxPropertySetHandle results) {
    (void)arguments;
    const NfxHost *state = (const NfxHost *)effect;
    const char *identifier = state->plugin ? state->plugin->pluginIdentifier : "";
    int rgb = strcmp(identifier, "composecraft.fixture.rgb") == 0;
    int alpha = strcmp(identifier, "composecraft.fixture.alpha") == 0;
    int rgb_unadvertised = strcmp(identifier, "composecraft.fixture.rgb_unadvertised") == 0;
    int alpha_unadvertised = strcmp(identifier, "composecraft.fixture.alpha_unadvertised") == 0;
    int rgb_requested = rgb || rgb_unadvertised;
    int alpha_requested = alpha || alpha_unadvertised;
    int none = strcmp(identifier, "composecraft.fixture.none") == 0;
    int alpha_source = strcmp(identifier, "composecraft.fixture.alpha_source") == 0;
    int invalid = strcmp(identifier, "composecraft.fixture.invalid") == 0;
    int gmic_legacy = strcmp(identifier, "eu.gmic.Sierpinski5Triangle") == 0;
    int host_validation = strcmp(identifier, "composecraft.fixture.host_validation") == 0;
    int arena_validation = strcmp(identifier, "composecraft.fixture.arena_descriptor") == 0;
    int arena_missing = strcmp(identifier, "composecraft.fixture.arena_missing_property") == 0;
    int arena_arrays = strcmp(identifier, "composecraft.fixture.arena_array_contract") == 0;
    int image_contract = strcmp(identifier, "composecraft.fixture.image_contract") == 0;
    int sequence_contract = strcmp(identifier, "composecraft.fixture.sequence_contract") == 0;
    int sequence_missing = strcmp(identifier, "composecraft.fixture.sequence_missing") == 0;
    int context_retry = strcmp(identifier, "composecraft.fixture.context_retry") == 0;
    int context_all_rejected = strcmp(identifier, "composecraft.fixture.context_all_rejected") == 0;
    int card3d_hint = strcmp(identifier, "composecraft.fixture.card3d_hint") == 0;
    int checker_project_extent = strcmp(identifier, "composecraft.fixture.checker_project_extent") == 0;
    int anaglyph_unsupported = strcmp(identifier, "composecraft.fixture.anaglyph_unsupported") == 0;
    if (sequence_missing && strcmp(action, kOfxImageEffectActionBeginSequenceRender) == 0) return kOfxStatErrMissingHostFeature;
    if (sequence_contract && (strcmp(action, kOfxImageEffectActionBeginSequenceRender) == 0 || strcmp(action, kOfxImageEffectActionEndSequenceRender) == 0)) {
        int interactive = -1;
        int sequential = -1;
        int interactive_render = -1;
        if (!arguments || fixture_properties->propGetInt(arguments, kOfxPropIsInteractive, 0, &interactive) != kOfxStatOK || interactive != 0) return kOfxStatErrMissingHostFeature;
        if (fixture_properties->propGetInt(arguments, kOfxImageEffectPropSequentialRenderStatus, 0, &sequential) != kOfxStatOK || sequential != 0) return kOfxStatErrMissingHostFeature;
        if (fixture_properties->propGetInt(arguments, kOfxImageEffectPropInteractiveRenderStatus, 0, &interactive_render) != kOfxStatOK || interactive_render != 0) return kOfxStatErrMissingHostFeature;
        return kOfxStatOK;
    }
    if (sequence_contract && strcmp(action, kOfxImageEffectActionRender) == 0) {
        int draft = -1;
        const char *quality = NULL;
        if (fixture_properties->propGetInt(arguments, kOfxImageEffectPropRenderQualityDraft, 0, &draft) != kOfxStatOK || draft != 0) return kOfxStatErrMissingHostFeature;
        if (fixture_properties->propGetString(arguments, "OfxImageEffectPropRenderQuality", 0, &quality) != kOfxStatOK || !quality || quality[0]) return kOfxStatErrMissingHostFeature;
    }
    if (strcmp(action, kOfxActionLoad) == 0) {
        fixture_properties = fixture_host->fetchSuite(fixture_host->host, kOfxPropertySuite, 1);
        fixture_images = fixture_host->fetchSuite(fixture_host->host, kOfxImageEffectSuite, 1);
        fixture_parameters = fixture_host->fetchSuite(fixture_host->host, kOfxParameterSuite, 1);
        if (host_validation && !fixture_required_host_properties()) return kOfxStatErrMissingHostFeature;
        return fixture_properties && fixture_images && fixture_parameters ? kOfxStatOK : kOfxStatFailed;
    }
    if (strcmp(action, kOfxActionDescribe) == 0) {
        OfxPropertySetHandle properties;
        if (fixture_images->getPropertySet((OfxImageEffectHandle)effect, &properties) != kOfxStatOK) return kOfxStatFailed;
        if (arena_validation && !fixture_arena_descriptor_properties(effect)) return kOfxStatErrMissingHostFeature;
        if (arena_missing) {
            const char *value = NULL;
            if (fixture_properties->propGetString(properties, "ArenaHostRequiredProbe", 0, &value) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
        }
        if (arena_arrays) {
            int contexts = -1;
            int depths = -1;
            if (fixture_properties->propGetDimension(properties, kOfxImageEffectPropSupportedContexts, &contexts) != kOfxStatOK || contexts != 0) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedContexts, contexts, kOfxImageEffectContextGeneral) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propGetDimension(properties, kOfxImageEffectPropSupportedContexts, &contexts) != kOfxStatOK || contexts != 1) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propGetDimension(properties, kOfxImageEffectPropSupportedPixelDepths, &depths) != kOfxStatOK || depths != 0) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedPixelDepths, depths, kOfxBitDepthFloat) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
        }
        if (context_retry || context_all_rejected) fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedContexts, 1, kOfxImageEffectContextGeneral);
        fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedContexts, 0, kOfxImageEffectContextFilter);
        fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedPixelDepths, 0, kOfxBitDepthFloat);
        fixture_properties->propSetInt(properties, kOfxImageEffectPropSupportsTiles, 0, 1);
        return kOfxStatOK;
    }
    if (strcmp(action, kOfxImageEffectActionDescribeInContext) == 0) {
        if (anaglyph_unsupported) return kOfxStatErrUnsupported;
        if (card3d_hint) {
            OfxParamSetHandle set;
            OfxPropertySetHandle parameter_props;
            const char *hint = NULL;
            if (fixture_images->getParamSet((OfxImageEffectHandle)effect, &set) != kOfxStatOK) return kOfxStatFailed;
            if (fixture_parameters->paramDefine(set, kOfxParamTypeChoice, "camprojection_mode", &parameter_props) != kOfxStatOK) return kOfxStatFailed;
            if (fixture_properties->propGetString(parameter_props, kOfxParamPropHint, 0, &hint) != kOfxStatOK || !hint || *hint) return kOfxStatErrMissingHostFeature;
        }
        if (context_retry || context_all_rejected) {
            const char *context = NULL;
            if (!arguments || fixture_properties->propGetString(arguments, kOfxImageEffectPropContext, 0, &context) != kOfxStatOK) return kOfxStatFailed;
            OfxParamSetHandle set;
            OfxPropertySetHandle properties;
            if (fixture_images->getParamSet((OfxImageEffectHandle)effect, &set) != kOfxStatOK) return kOfxStatFailed;
            if (strcmp(context, kOfxImageEffectContextFilter) == 0) {
                if (fixture_images->clipDefine((OfxImageEffectHandle)effect, "DiscardedSource", &properties) != kOfxStatOK) return kOfxStatFailed;
                if (fixture_parameters->paramDefine(set, kOfxParamTypeDouble3D, "DiscardedParameter", &properties) != kOfxStatOK) return kOfxStatFailed;
                return kOfxStatErrMissingHostFeature;
            }
            if (strcmp(context, kOfxImageEffectContextGeneral) != 0) return kOfxStatFailed;
            if (((NfxHost *)effect)->clips_count != 0 || ((NfxHost *)effect)->parameters.count != 0) return kOfxStatFailed;
            if (fixture_images->clipDefine((OfxImageEffectHandle)effect, "Source", &properties) != kOfxStatOK) return kOfxStatFailed;
            if (fixture_images->clipDefine((OfxImageEffectHandle)effect, "Output", &properties) != kOfxStatOK) return kOfxStatFailed;
            if (fixture_parameters->paramDefine(set, kOfxParamTypeDouble, "gain", &properties) != kOfxStatOK) return kOfxStatFailed;
            if (context_all_rejected) {
                double value;
                fixture_properties->propGetDouble(properties, "Card3DRequiredParameterProperty", 0, &value);
                return kOfxStatErrMissingHostFeature;
            }
            return kOfxStatOK;
        }
        OfxPropertySetHandle properties;
        OfxParamSetHandle set;
        if (fixture_images->clipDefine((OfxImageEffectHandle)effect, "Source", &properties) != kOfxStatOK) return kOfxStatFailed;
        if (rgb || alpha_source) fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedComponents, 0, rgb ? kOfxImageComponentRGB : kOfxImageComponentAlpha);
        if (fixture_images->clipDefine((OfxImageEffectHandle)effect, "Output", &properties) != kOfxStatOK) return kOfxStatFailed;
        if (rgb || alpha) fixture_properties->propSetString(properties, kOfxImageEffectPropSupportedComponents, 0, rgb ? kOfxImageComponentRGB : kOfxImageComponentAlpha);
        if (fixture_images->getParamSet((OfxImageEffectHandle)effect, &set) != kOfxStatOK) return kOfxStatFailed;
        if (arena_arrays) {
            OfxPropertySetHandle page;
            if (fixture_parameters->paramDefine(set, kOfxParamTypePage, "Controls", &page) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            int children = -1;
            if (fixture_properties->propGetDimension(page, kOfxParamPropPageChild, &children) != kOfxStatOK || children != 0) return kOfxStatErrMissingHostFeature;
            OfxPropertySetHandle choice;
            if (fixture_parameters->paramDefine(set, kOfxParamTypeChoice, "pixel", &choice) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            int options = -1;
            if (fixture_properties->propGetDimension(choice, kOfxParamPropChoiceOption, &options) != kOfxStatOK || options != 0) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(choice, kOfxParamPropChoiceOption, options, "Undefined") != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(page, kOfxParamPropPageChild, children, "pixel") != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propGetDimension(choice, kOfxParamPropChoiceOption, &options) != kOfxStatOK || options != 1) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propReset(choice, kOfxParamPropChoiceOption) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propGetDimension(choice, kOfxParamPropChoiceOption, &options) != kOfxStatOK || options != 0) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(choice, kOfxParamPropChoiceOption, options, "Undefined") != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propGetDimension(page, kOfxParamPropPageChild, &children) != kOfxStatOK || children != 1) return kOfxStatErrMissingHostFeature;
            fixture_properties->propSetString(choice, kOfxParamPropChoiceOption, 1, "Mirror");
            fixture_properties->propSetString(choice, kOfxParamPropChoiceOption, 2, "Tile");
            fixture_properties->propSetInt(choice, kOfxParamPropChoiceOrder, 0, 3);
            fixture_properties->propSetInt(choice, kOfxParamPropChoiceOrder, 1, 1);
            fixture_properties->propSetInt(choice, kOfxParamPropChoiceOrder, 2, 2);
            fixture_properties->propSetInt(choice, kOfxParamPropDefault, 0, 2);
            OfxPropertySetHandle group;
            if (fixture_parameters->paramDefine(set, kOfxParamTypeGroup, "matrix", &group) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(page, kOfxParamPropPageChild, 1, "matrix") != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            OfxPropertySetHandle member;
            if (fixture_parameters->paramDefine(set, kOfxParamTypeDouble, "matrix00", &member) != kOfxStatOK) return kOfxStatErrMissingHostFeature;
            if (fixture_properties->propSetString(member, kOfxParamPropParent, 0, "matrix") != kOfxStatOK) return kOfxStatErrMissingHostFeature;
        }
        if (fixture_parameters->paramDefine(set, kOfxParamTypeDouble, "gain", &properties) != kOfxStatOK) return kOfxStatFailed;
        fixture_properties->propSetDouble(properties, kOfxParamPropDefault, 0, 1.0);
        return kOfxStatOK;
    }
    if (strcmp(action, kOfxImageEffectActionGetClipPreferences) == 0) {
        if (gmic_legacy) {
            fixture_gmic_preferences_calls++;
            fixture_properties->propSetString(results, "OfxImageClipPropComponents_Output", 0, kOfxImageComponentAlpha);
        }
        if (rgb_requested) {
            fixture_properties->propSetString(results, "OfxImageClipPropComponents_Source", 0, kOfxImageComponentRGB);
            fixture_properties->propSetString(results, "OfxImageClipPropComponents_Output", 0, kOfxImageComponentRGB);
        }
        if (alpha_requested) fixture_properties->propSetString(results, "OfxImageClipPropComponents_Output", 0, kOfxImageComponentAlpha);
        if (none) fixture_properties->propSetString(results, "OfxImageClipPropComponents_Source", 0, kOfxImageComponentNone);
        if (invalid) fixture_properties->propSetString(results, "OfxImageClipPropComponents_Output", 0, "UnsupportedFixtureFormat");
        return kOfxStatOK;
    }
    if (strcmp(action, kOfxImageEffectActionGetRegionsOfInterest) == 0) {
        double values[] = {0.0, 0.0, 3.0, 2.0};
        for (int axis = 0; axis < 4; ++axis) fixture_properties->propSetDouble(results, "OfxImageClipPropRoI_Source", axis, values[axis]);
        return kOfxStatOK;
    }
    if (strcmp(action, kOfxImageEffectActionGetRegionOfDefinition) == 0) {
        OfxImageClipHandle source;
        OfxRectD bounds;
        if (fixture_images->clipGetHandle((OfxImageEffectHandle)effect, "Source", &source, NULL) != kOfxStatOK) return kOfxStatFailed;
        if (fixture_images->clipGetRegionOfDefinition(source, 7.0, &bounds) != kOfxStatOK) return kOfxStatReplyDefault;
        fixture_properties->propSetDouble(results, kOfxImageEffectPropRegionOfDefinition, 0, bounds.x1);
        fixture_properties->propSetDouble(results, kOfxImageEffectPropRegionOfDefinition, 1, bounds.y1);
        fixture_properties->propSetDouble(results, kOfxImageEffectPropRegionOfDefinition, 2, bounds.x2);
        fixture_properties->propSetDouble(results, kOfxImageEffectPropRegionOfDefinition, 3, bounds.y2);
        return kOfxStatOK;
    }
    if (checker_project_extent && strcmp(action, kOfxActionCreateInstance) == 0) {
        OfxPropertySetHandle properties = NULL;
        double extent_x = 0.0;
        double extent_y = 0.0;
        if (fixture_images->getPropertySet((OfxImageEffectHandle)effect, &properties) != kOfxStatOK) return kOfxStatFailed;
        if (fixture_properties->propGetDouble(properties, kOfxImageEffectPropProjectExtent, 0, &extent_x) != kOfxStatOK || extent_x != 48.0) return kOfxStatErrMissingHostFeature;
        if (fixture_properties->propGetDouble(properties, kOfxImageEffectPropProjectExtent, 1, &extent_y) != kOfxStatOK || extent_y != 27.0) return kOfxStatErrMissingHostFeature;
    }
    if (strcmp(action, kOfxActionCreateInstance) == 0 || strcmp(action, kOfxActionDestroyInstance) == 0 || strcmp(action, kOfxActionUnload) == 0) return kOfxStatOK;
    if (strcmp(action, kOfxImageEffectActionRender) != 0) return kOfxStatReplyDefault;
    OfxImageClipHandle source;
    OfxImageClipHandle output;
    OfxPropertySetHandle source_image;
    OfxPropertySetHandle output_image;
    OfxParamSetHandle set;
    OfxParamHandle gain_param;
    double gain = 1.0;
    if (fixture_images->clipGetHandle((OfxImageEffectHandle)effect, "Source", &source, NULL) != kOfxStatOK) return kOfxStatFailed;
    if (fixture_images->clipGetHandle((OfxImageEffectHandle)effect, "Output", &output, NULL) != kOfxStatOK) return kOfxStatFailed;
    if (fixture_images->clipGetImage(source, 7.0, NULL, &source_image) != kOfxStatOK) return kOfxStatFailed;
    if (strcmp(identifier, "composecraft.fixture.optional_image_transform") == 0) {
        void *inverse = NULL;
        int dimension = 99;
        int pointer_status = fixture_properties->propGetPointer(source_image, "OfxPropInverseDistortionFunction", 0, &inverse);
        int dimension_status = fixture_properties->propGetDimension(source_image, "OfxPropMatrix3x3", &dimension);
        if (pointer_status != kOfxStatErrUnknown || inverse != NULL || dimension_status != kOfxStatErrUnknown || dimension != 0) {
            fixture_images->clipReleaseImage(source_image);
            return kOfxStatErrMissingHostFeature;
        }
    }
    if (strcmp(identifier, "composecraft.fixture.render_missing_image_property") == 0) {
        const char *missing_value = NULL;
        int missing_status = fixture_properties->propGetString(source_image, "FixtureRequiredSourceProperty", 0, &missing_value);
        return missing_status == kOfxStatErrUnknown ? kOfxStatErrMissingHostFeature : kOfxStatFailed;
    }
    if (fixture_images->clipGetImage(output, 7.0, NULL, &output_image) != kOfxStatOK) return kOfxStatFailed;
    if (image_contract) {
        const char *source_identifier = NULL;
        const char *output_identifier = NULL;
        double scale_x = 0.0;
        double scale_y = 0.0;
        int valid = fixture_properties->propGetString(source_image, kOfxImagePropUniqueIdentifier, 0, &source_identifier) == kOfxStatOK && source_identifier && source_identifier[0]
            && fixture_properties->propGetString(output_image, kOfxImagePropUniqueIdentifier, 0, &output_identifier) == kOfxStatOK && output_identifier && output_identifier[0]
            && strcmp(source_identifier, output_identifier) != 0
            && fixture_properties->propGetDouble(source_image, kOfxImageEffectPropRenderScale, 0, &scale_x) == kOfxStatOK && scale_x == 1.0
            && fixture_properties->propGetDouble(output_image, kOfxImageEffectPropRenderScale, 1, &scale_y) == kOfxStatOK && scale_y == 1.0;
        if (!valid) {
            fixture_images->clipReleaseImage(source_image);
            fixture_images->clipReleaseImage(output_image);
            return kOfxStatErrMissingHostFeature;
        }
    }
    if (fixture_images->getParamSet((OfxImageEffectHandle)effect, &set) != kOfxStatOK) return kOfxStatFailed;
    if (fixture_parameters->paramGetHandle(set, "gain", &gain_param, NULL) != kOfxStatOK) return kOfxStatFailed;
    fixture_parameters->paramGetValueAtTime(gain_param, 7.0, &gain);
    if (strcmp(identifier, "composecraft.fixture.render_missing_feature") == 0) {
        fixture_images->clipReleaseImage(source_image);
        fixture_images->clipReleaseImage(output_image);
        return kOfxStatErrMissingHostFeature;
    }
    float *input = NULL;
    float *result = NULL;
    fixture_properties->propGetPointer(source_image, kOfxImagePropData, 0, (void **)&input);
    fixture_properties->propGetPointer(output_image, kOfxImagePropData, 0, (void **)&result);
    int source_bounds[4] = {0};
    int output_bounds[4] = {0};
    int source_row_bytes = 0;
    int output_row_bytes = 0;
    for (int i = 0; i < 4; i++) {
        fixture_properties->propGetInt(source_image, kOfxImagePropBounds, i, &source_bounds[i]);
        fixture_properties->propGetInt(output_image, kOfxImagePropBounds, i, &output_bounds[i]);
    }
    fixture_properties->propGetInt(source_image, kOfxImagePropRowBytes, 0, &source_row_bytes);
    fixture_properties->propGetInt(output_image, kOfxImagePropRowBytes, 0, &output_row_bytes);
    for (int y = output_bounds[1]; y < output_bounds[3]; ++y) {
        for (int x = output_bounds[0]; x < output_bounds[2]; ++x) {
            if (x < source_bounds[0] || y < source_bounds[1] || x >= source_bounds[2] || y >= source_bounds[3]) continue;
            const float *from = (float *)((const char *)input + (y - source_bounds[1]) * source_row_bytes) + (x - source_bounds[0]) * (alpha_source ? 1 : rgb_requested ? 3 : 4);
            float *to = (float *)((char *)result + (y - output_bounds[1]) * output_row_bytes) + (x - output_bounds[0]) * (alpha_requested ? 1 : rgb_requested ? 3 : 4);
            if (alpha_requested) { to[0] = from[3]; continue; }
            if (alpha_source) { to[0] = 0.0f; to[1] = 0.0f; to[2] = 0.0f; to[3] = from[0]; continue; }
            for (int channel = 0; channel < (rgb_requested ? 3 : 4); channel++) to[channel] = channel == 3 ? from[channel] : (float)(from[channel] * gain);
        }
    }
    fixture_images->clipReleaseImage(source_image);
    fixture_images->clipReleaseImage(output_image);
    return kOfxStatOK;
}

int composecraft_ofx_native_self_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.gain", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    double gain = 2.0;
    if (!composecraft_ofx_host_set_parameter(host, "gain", &gain, 1, NULL)) { composecraft_ofx_host_destroy(host); return 3; }
    float input[] = {0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f};
    float *inputs[] = { input };
    float output[16] = {0};
    int result = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    if (!result) return 4;
    if (output[0] < 0.199f || output[0] > 0.201f) return 5;
    if (output[3] != 1.0f) return 6;
    return 0;
}

int composecraft_ofx_native_image_contract_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.image_contract", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float input[] = {0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f, 0.1f,0.2f,0.3f,1.0f};
    float *inputs[] = {input};
    float output[16] = {0};
    int ok = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return ok ? 0 : 3;
}

int composecraft_ofx_native_tile_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.gain", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 3, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    if (!composecraft_ofx_host_supports_tiles(host)) { composecraft_ofx_host_destroy(host); return 3; }
    double gain = 2.0;
    if (!composecraft_ofx_host_set_parameter(host, "gain", &gain, 1, NULL)) { composecraft_ofx_host_destroy(host); return 4; }
    float pixels[] = {0.1f,0.2f,0.3f,1.0f, 0.2f,0.3f,0.4f,1.0f, 0.3f,0.4f,0.5f,1.0f, 0.4f,0.5f,0.6f,1.0f, 0.5f,0.6f,0.7f,1.0f, 0.6f,0.7f,0.8f,1.0f};
    NfxImagePlane source = {pixels, 0, 0, 3, 2, {0, 0, 3, 2}, 3 * 4 * sizeof(float)};
    double rod[4] = {0};
    if (!composecraft_ofx_host_output_rod(host, &source, 1, 7.0, rod, error, sizeof(error)) || rod[2] != 3.0 || rod[3] != 2.0) { composecraft_ofx_host_destroy(host); return 5; }
    int requested[4] = {1, 0, 2, 2};
    int input_roi[4] = {0};
    if (!composecraft_ofx_host_input_rois(host, &source, 1, 7.0, requested, input_roi, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 9; }
    if (input_roi[0] != 0 || input_roi[1] != 0 || input_roi[2] != 3 || input_roi[3] != 2) { composecraft_ofx_host_destroy(host); return 10; }
    float result[8] = {0};
    NfxImagePlane output = {result, 1, 0, 2, 2, {0, 0, 3, 2}, 4 * sizeof(float)};
    const int window[4] = {1, 0, 2, 2};
    int ok = composecraft_ofx_host_render_planes(host, &source, 1, &output, window, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    if (!ok) return 6;
    if (result[0] < 0.399f || result[0] > 0.401f || result[4] < 0.999f || result[4] > 1.001f) return 7;
    if (result[3] != 1.0f || result[7] != 1.0f) return 8;
    return 0;
}

int composecraft_ofx_native_components_test(void) {
    char error[1024] = {0};
    const char *ids[] = {"composecraft.fixture.rgb", "composecraft.fixture.alpha", "composecraft.fixture.alpha_source"};
    for (int mode = 0; mode < 3; ++mode) {
        OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, ids[mode], 1, 0, fixture_set_host, fixture_entry };
        void *host = composecraft_ofx_host_create();
        if (!host) return 1;
        if (!composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2 + mode; }
        float source_pixels[] = {0.1f,0.2f,0.3f,0.25f, 0.4f,0.5f,0.6f,0.75f};
        float result_pixels[8] = {0};
        float *sources[] = {source_pixels};
        if (!composecraft_ofx_host_render(host, sources, 1, result_pixels, 2, 1, 7.0, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 4 + mode; }
        composecraft_ofx_host_destroy(host);
        if (mode == 0) {
            if (fabsf(result_pixels[0] - 0.1f) > 0.00001f || fabsf(result_pixels[1] - 0.2f) > 0.00001f || fabsf(result_pixels[3] - 1.0f) > 0.00001f) return 6;
            if (fabsf(result_pixels[4] - 0.4f) > 0.00001f || fabsf(result_pixels[7] - 1.0f) > 0.00001f) return 7;
        } else {
            if (fabsf(result_pixels[0]) > 0.00001f || fabsf(result_pixels[3] - 0.25f) > 0.00001f) return 8;
            if (fabsf(result_pixels[4]) > 0.00001f || fabsf(result_pixels[7] - 0.75f) > 0.00001f) return 9;
        }
    }
    return 0;
}

int composecraft_ofx_native_optional_input_test(void) {
    OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.none", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    NfxImagePlane missing = {0};
    double rod[4] = {0};
    int ok = composecraft_ofx_host_output_rod(host, &missing, 1, 7.0, rod, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return ok && rod[2] == 2.0 && rod[3] == 1.0 ? 0 : 3;
}

int composecraft_ofx_native_invalid_component_test(void) {
    OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.invalid", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 1, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    NfxImagePlane source = {0};
    double rod[4] = {0};
    int ok = composecraft_ofx_host_output_rod(host, &source, 1, 7.0, rod, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return !ok && strstr(error, "UnsupportedFixtureFormat") ? 0 : 3;
}

int composecraft_ofx_native_advertisement_fallback_test(void) {
    const char *identifiers[] = { "composecraft.fixture.alpha_unadvertised", "composecraft.fixture.rgb_unadvertised" };
    for (int mode = 0; mode < 2; ++mode) {
        const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, identifiers[mode], 1, 0, fixture_set_host, fixture_entry };
        void *host = composecraft_ofx_host_create();
        if (!host) return 1;
        char error[1024] = {0};
        if (!composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2 + mode; }
        float source[] = { 0.1f, 0.2f, 0.3f, 0.25f, 0.4f, 0.5f, 0.6f, 0.75f };
        float result[8] = {0};
        float *inputs[] = { source };
        int ok = composecraft_ofx_host_render(host, inputs, 1, result, 2, 1, 7.0, error, sizeof(error));
        composecraft_ofx_host_destroy(host);
        if (ok || !strstr(error, "not declared by the clip")) return 4 + mode;
    }
    return 0;
}

int composecraft_ofx_native_gmic_rgba_compatibility_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "eu.gmic.Sierpinski5Triangle", 1, 0, fixture_set_host, fixture_entry };
    fixture_gmic_preferences_calls = 0;
    void *handle = composecraft_ofx_host_create();
    if (!handle) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(handle, &plugin, 2, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(handle); return 2; }
    NfxHost *host = handle;
    if (nfx_props_count(&host->host_props, kOfxImageEffectPropSupportedComponents) != 1 || composecraft_ofx_host_supports_tiles(handle)) { composecraft_ofx_host_destroy(handle); return 3; }
    float source[] = {0.1f, 0.2f, 0.3f, 0.4f, 0.5f, 0.6f, 0.7f, 0.8f};
    float result[8] = {0};
    float *inputs[] = { source };
    NfxImagePlane source_plane = {source, 0, 0, 2, 1, {0, 0, 2, 1}, 2 * 4 * sizeof(float)};
    double rod[4] = {0};
    if (!composecraft_ofx_host_output_rod(handle, &source_plane, 1, 7.0, rod, error, sizeof(error)) || rod[2] != 2.0 || rod[3] != 1.0) { composecraft_ofx_host_destroy(handle); return 4; }
    if (!composecraft_ofx_host_render(handle, inputs, 1, result, 2, 1, 7.0, error, sizeof(error))) { composecraft_ofx_host_destroy(handle); return 5; }
    composecraft_ofx_host_destroy(handle);
    if (fixture_gmic_preferences_calls != 0) return 6;
    for (int i = 0; i < 8; ++i) if (fabsf(result[i] - source[i]) > 0.00001f) return 7;
    return 0;
}

int composecraft_ofx_native_host_properties_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.host_validation", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return initialized ? 0 : 2;
}

int composecraft_ofx_native_arena_descriptor_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.arena_descriptor", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return initialized ? 0 : 2;
}

int composecraft_ofx_native_arena_failure_trace_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.arena_missing_property", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    if (initialized) return 2;
    if (!strstr(error, "OfxActionDescribe") || !strstr(error, "ArenaHostRequiredProbe")) return 3;
    return 0;
}

int composecraft_ofx_native_arena_array_contract_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.arena_array_contract", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return initialized ? 0 : 2;
}

int composecraft_ofx_native_sequence_contract_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.sequence_contract", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float pixels[] = {0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f};
    float *inputs[] = {pixels};
    float output[16] = {0};
    int ok = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return ok ? 0 : 3;
}

int composecraft_ofx_native_sequence_failure_stage_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.sequence_missing", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float pixels[] = {0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f,0.1f,0.2f,0.3f,1.0f};
    float *inputs[] = {pixels};
    float output[16] = {0};
    int ok = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return !ok && strstr(error, "BeginSequenceRender returned status 4") ? 0 : 3;
}

int composecraft_ofx_native_context_fallback_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.context_retry", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    NfxHost *state = host;
    int valid = initialized && strcmp(state->context, kOfxImageEffectContextGeneral) == 0 && state->clips_count == 2 && state->input_count == 1 && state->parameters.count == 1 && strcmp(state->parameters.params[0].name, "gain") == 0;
    composecraft_ofx_host_destroy(host);
    return valid ? 0 : 2;
}

int composecraft_ofx_native_context_failure_details_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.context_all_rejected", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int initialized = composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error));
    int valid = !initialized && strstr(error, "OfxImageEffectContextFilter: status 4") && strstr(error, "OfxImageEffectContextGeneral: status 4") && strstr(error, "parameter gain missing Card3DRequiredParameterProperty");
    composecraft_ofx_host_destroy(host);
    return valid ? 0 : 2;
}

int composecraft_ofx_native_card3d_parameter_hint_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.card3d_hint", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int ok = composecraft_ofx_host_initialize(host, &plugin, 48, 27, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return ok ? 0 : 2;
}

int composecraft_ofx_native_checker_project_extent_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.checker_project_extent", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int ok = composecraft_ofx_host_initialize(host, &plugin, 48, 27, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return ok ? 0 : 2;
}

int composecraft_ofx_native_anaglyph_rejection_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.anaglyph_unsupported", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    int ok = composecraft_ofx_host_initialize(host, &plugin, 48, 27, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    return !ok && strstr(error, "OfxImageEffectContextFilter: status 5") ? 0 : 2;
}

int composecraft_ofx_native_image_property_trace_test(void) {
    NfxHost host = {0};
    NfxProps *image = malloc(sizeof(*image));
    if (!image) return 1;
    nfx_props_init(image);
    image->heap_allocated = 1;
    image->diagnostic_host = &host;
    snprintf(image->diagnostic_clip, sizeof(image->diagnostic_clip), "Source");
    const char *value = NULL;
    if (nfx_property_suite.propGetString((OfxPropertySetHandle)image, "ArenaRequiredImageProperty", 0, &value) != kOfxStatErrUnknown) return 2;
    if (!strstr(host.render_image_last_failure, "Source.ArenaRequiredImageProperty string[0] status=3")) return 3;
    if (host.render_image_failed_reads != 1) return 4;
    if (nfx_image_suite.clipReleaseImage((OfxPropertySetHandle)image) != kOfxStatOK) return 5;
    if (!strstr(host.render_property_probe, "image[Source]")) return 6;
    if (!strstr(host.render_property_probe, "ArenaRequiredImageProperty")) return 7;
    return 0;
}

int composecraft_ofx_native_render_suite_trace_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.render_missing_feature", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float pixels[] = {0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f};
    float *inputs[] = {pixels};
    float output[16] = {0};
    int ok = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    composecraft_ofx_host_destroy(host);
    if (ok) return 3;
    if (!strstr(error, "OFX Render returned status 4")) return 4;
    if (!strstr(error, "clipGetImage Source=0")) return 5;
    if (!strstr(error, "clipGetImage Output=0")) return 6;
    if (!strstr(error, "gain=0")) return 7;
    if (!strstr(error, "clipReleaseImage Source=0")) return 8;
    return 0;
}

int composecraft_ofx_native_image_failure_render_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.render_missing_image_property", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[4096] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float pixels[] = {0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f, 0.1f, 0.2f, 0.3f, 1.0f};
    float *inputs[] = {pixels};
    float output[16] = {0};
    int ok = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    int images_remaining = ((NfxHost *)host)->live_image_count;
    unsigned int reclaimed = ((NfxHost *)host)->render_reclaimed_images;
    composecraft_ofx_host_destroy(host);
    if (ok) return 3;
    if (!strstr(error, "OFX Render returned status 4")) return 4;
    if (!strstr(error, "clipGetImage Source=0")) return 5;
    if (!strstr(error, "image property failure: Source.FixtureRequiredSourceProperty string[0] status=3")) return 6;
    if (strstr(error, "clipGetImage Output=0")) return 7;
    if (!strstr(error, "first image failure: Source.FixtureRequiredSourceProperty string[0] status=3")) return 8;
    if (!strstr(error, "image access sequence: Source.FixtureRequiredSourceProperty string[0] status=3")) return 9;
    if (!strstr(error, "unreleased images reclaimed=1")) return 10;
    if (images_remaining != 0 || reclaimed != 1) return 11;
    return 0;
}

int composecraft_ofx_native_optional_image_transform_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.optional_image_transform", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[4096] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 2, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    float pixels[] = {0.1f, 0.2f, 0.3f, 1.0f, 0.4f, 0.5f, 0.6f, 1.0f, 0.7f, 0.8f, 0.9f, 1.0f, 0.2f, 0.1f, 0.5f, 1.0f};
    float *inputs[] = {pixels};
    float output[16] = {0};
    int success = composecraft_ofx_host_render(host, inputs, 1, output, 2, 2, 7.0, error, sizeof(error));
    unsigned int live_images = ((NfxHost *)host)->live_image_count;
    composecraft_ofx_host_destroy(host);
    if (!success) return 3;
    if (live_images != 0) return 4;
    for (int i = 0; i < 16; ++i) if (fabsf(output[i] - pixels[i]) > 0.00001f) return 5;
    return 0;
}


int composecraft_ofx_native_choice_descriptor_metadata_test(void) {
    const OfxPlugin plugin = { "OfxImageEffectPluginAPI", 1, "composecraft.fixture.arena_array_contract", 1, 0, fixture_set_host, fixture_entry };
    void *host = composecraft_ofx_host_create();
    if (!host) return 1;
    char error[1024] = {0};
    if (!composecraft_ofx_host_initialize(host, &plugin, 2, 1, error, sizeof(error))) { composecraft_ofx_host_destroy(host); return 2; }
    int result = 0;
    if (composecraft_ofx_host_parameter_choice_count(host, 1) != 3) result = 3;
    else if (strcmp(composecraft_ofx_host_parameter_choice_option(host, 1, 0), "Undefined") != 0) result = 4;
    else if (strcmp(composecraft_ofx_host_parameter_choice_option(host, 1, 1), "Mirror") != 0) result = 5;
    else if (strcmp(composecraft_ofx_host_parameter_choice_option(host, 1, 2), "Tile") != 0) result = 6;
    else if (composecraft_ofx_host_parameter_choice_order(host, 1, 0) != 3) result = 7;
    else if (composecraft_ofx_host_parameter_choice_order(host, 1, 1) != 1) result = 8;
    else if (composecraft_ofx_host_parameter_page_child_count(host, 0) != 2) result = 9;
    else if (strcmp(composecraft_ofx_host_parameter_page_child(host, 0, 1), "matrix") != 0) result = 10;
    else if (strcmp(composecraft_ofx_host_parameter_parent(host, 3), "matrix") != 0) result = 11;
    composecraft_ofx_host_destroy(host);
    return result;
}
