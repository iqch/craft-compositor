#ifndef _WIN32
#define _POSIX_C_SOURCE 200809L
#endif
#include "host_internal.h"
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif

static OfxStatus nfx_effect_properties(OfxImageEffectHandle effect, OfxPropertySetHandle *properties) {
    NfxHost *host = (NfxHost *)effect;
    if (!host || !properties) return kOfxStatErrBadHandle;
    *properties = (OfxPropertySetHandle)&host->effect_props;
    return kOfxStatOK;
}

static OfxStatus nfx_effect_parameters(OfxImageEffectHandle effect, OfxParamSetHandle *parameters) {
    NfxHost *host = (NfxHost *)effect;
    if (!host || !parameters) return kOfxStatErrBadHandle;
    *parameters = (OfxParamSetHandle)&host->parameters;
    return kOfxStatOK;
}

static OfxStatus nfx_clip_define(OfxImageEffectHandle effect, const char *name, OfxPropertySetHandle *properties) {
    NfxHost *host = (NfxHost *)effect;
    if (!host || !name || strlen(name) >= 128 || host->clips_count >= 32) return kOfxStatErrBadHandle;
    for (int i = 0; i < host->clips_count; ++i) if (strcmp(host->clips[i].name, name) == 0) return kOfxStatErrExists;
    NfxClip *clip = &host->clips[host->clips_count];
    memset(clip, 0, sizeof(*clip));
    strcpy(clip->name, name);
    clip->host = host;
    clip->output = strcmp(name, "Output") == 0;
    clip->index = clip->output ? -1 : host->input_count++;
    clip->components = 4;
    nfx_props_init(&clip->props);
    const char *kind = kOfxTypeClip;
    nfx_props_set(&clip->props, kOfxPropType, 1, 0, &kind);
    nfx_props_set(&clip->props, kOfxPropName, 1, 0, &name);
    const char *rgba = kOfxImageComponentRGBA;
    nfx_props_set(&clip->props, kOfxImageEffectPropSupportedComponents, 1, 0, &rgba);
    int connected = 1;
    nfx_props_set(&clip->props, kOfxImageClipPropConnected, 3, 0, &connected);
    host->clips_count++;
    if (properties) *properties = (OfxPropertySetHandle)&clip->props;
    return kOfxStatOK;
}

static OfxStatus nfx_clip_get(OfxImageEffectHandle effect, const char *name, OfxImageClipHandle *clip, OfxPropertySetHandle *properties) {
    NfxHost *host = (NfxHost *)effect;
    if (!host || !name || !clip) return kOfxStatErrBadHandle;
    for (int i = 0; i < host->clips_count; ++i) {
        if (strcmp(host->clips[i].name, name) != 0) continue;
        *clip = (OfxImageClipHandle)&host->clips[i];
        if (properties) *properties = (OfxPropertySetHandle)&host->clips[i].props;
        return kOfxStatOK;
    }
    return kOfxStatErrUnknown;
}

static OfxStatus nfx_clip_properties(OfxImageClipHandle handle, OfxPropertySetHandle *properties) {
    NfxClip *clip = (NfxClip *)handle;
    if (!clip || !properties) return kOfxStatErrBadHandle;
    *properties = (OfxPropertySetHandle)&clip->props;
    return kOfxStatOK;
}

static void nfx_image_props(NfxProps *properties, NfxImagePlane plane, const NfxClip *clip) {
    nfx_props_init(properties);
    properties->diagnostic_host = clip->host;
    snprintf(properties->diagnostic_clip, sizeof(properties->diagnostic_clip), "%s", clip->name);
    const char *type = kOfxTypeImage;
    const char *components = nfx_component_name(clip->components);
    const char *depth = kOfxBitDepthFloat;
    const char *premul = clip->components == 4 ? kOfxImagePreMultiplied : kOfxImageOpaque;
    const char *field = kOfxImageFieldNone;
    int bounds[] = {plane.x1, plane.y1, plane.x2, plane.y2};
    int row_bytes = plane.row_bytes;
    double pixel_aspect = 1.0;
    double render_scale = 1.0;
    char image_identifier[256];
    snprintf(image_identifier, sizeof(image_identifier), "ComposeCraft:%p:%llu:%s:%.9g:%d,%d,%d,%d", (void *)clip->host, clip->host->image_generation, clip->name, clip->host->time, plane.x1, plane.y1, plane.x2, plane.y2);
    const char *unique_identifier = image_identifier;
    nfx_props_set(properties, kOfxImagePropUniqueIdentifier, 1, 0, &unique_identifier);
    nfx_props_set(properties, kOfxImageEffectPropRenderScale, 2, 0, &render_scale);
    nfx_props_set(properties, kOfxImageEffectPropRenderScale, 2, 1, &render_scale);
    nfx_props_set(properties, kOfxPropType, 1, 0, &type);
    nfx_props_set(properties, kOfxImageEffectPropComponents, 1, 0, &components);
    nfx_props_set(properties, kOfxImageEffectPropPixelDepth, 1, 0, &depth);
    nfx_props_set(properties, kOfxImageEffectPropPreMultiplication, 1, 0, &premul);
    nfx_props_set(properties, kOfxImagePropField, 1, 0, &field);
    nfx_props_set(properties, kOfxImagePropData, 4, 0, &plane.pixels);
    nfx_props_set(properties, kOfxImagePropRowBytes, 3, 0, &row_bytes);
    nfx_props_set(properties, kOfxImagePropPixelAspectRatio, 2, 0, &pixel_aspect);
    for (int i = 0; i < 4; ++i) {
        nfx_props_set(properties, kOfxImagePropBounds, 3, i, &bounds[i]);
        nfx_props_set(properties, kOfxImagePropRegionOfDefinition, 3, i, &plane.rod[i]);
    }
}

static OfxStatus nfx_clip_image(OfxImageClipHandle handle, OfxTime time, const OfxRectD *region, OfxPropertySetHandle *image) {
    NfxClip *clip = (NfxClip *)handle;
    if (!clip || !clip->host || !image) return kOfxStatErrBadHandle;
    NfxHost *host = clip->host;
    if (time != host->time) { nfx_trace_render(host, "clipGetImage time mismatch", kOfxStatFailed); return kOfxStatFailed; }
    NfxImagePlane plane = {0};
    if (clip->output) plane = host->output;
    else if (clip->index >= 0 && clip->index < host->input_count && host->inputs) plane = host->inputs[clip->index];
    if (!plane.pixels || plane.x1 >= plane.x2 || plane.y1 >= plane.y2) { nfx_trace_render(host, "clipGetImage unavailable buffer", kOfxStatFailed); return kOfxStatFailed; }
    if (region && (region->x2 <= plane.x1 || region->y2 <= plane.y1 || region->x1 >= plane.x2 || region->y1 >= plane.y2)) { nfx_trace_render(host, "clipGetImage unavailable region", kOfxStatFailed); return kOfxStatFailed; }
    if (host->live_image_count >= NFX_MAX_LIVE_IMAGES) { nfx_trace_render(host, "clipGetImage outstanding image limit", kOfxStatErrMemory); return kOfxStatErrMemory; }
    NfxProps *props = malloc(sizeof(*props));
    if (!props) { nfx_trace_render(host, "clipGetImage allocation", kOfxStatErrMemory); return kOfxStatErrMemory; }
    nfx_image_props(props, plane, clip);
    props->heap_allocated = 1;
    host->live_images[host->live_image_count++] = props;
    *image = (OfxPropertySetHandle)props;
    char operation[176];
    snprintf(operation, sizeof(operation), "clipGetImage %s", clip->name);
    nfx_trace_render(host, operation, kOfxStatOK);
    return kOfxStatOK;
}

void nfx_image_unregister(NfxHost *host, NfxProps *props) {
    if (!host || !props) return;
    for (unsigned int i = 0; i < host->live_image_count; ++i) {
        if (host->live_images[i] != props) continue;
        host->live_images[i] = host->live_images[--host->live_image_count];
        host->live_images[host->live_image_count] = NULL;
        return;
    }
}

unsigned int nfx_image_reclaim(NfxHost *host) {
    if (!host) return 0;
    unsigned int reclaimed = 0;
    while (host->live_image_count) {
        NfxProps *props = host->live_images[--host->live_image_count];
        host->live_images[host->live_image_count] = NULL;
        if (!props) continue;
        props->diagnostic_host = NULL;
        nfx_props_clear(props);
        free(props);
        reclaimed++;
    }
    return reclaimed;
}

static OfxStatus nfx_clip_release(OfxPropertySetHandle image) {
    NfxProps *props = (NfxProps *)image;
    if (!props || props->magic != NFX_MAGIC || !props->heap_allocated) return kOfxStatErrBadHandle;
    if (props->diagnostic_host && props->missing_property_reads) {
        char *report = props->diagnostic_host->render_property_probe;
        size_t used = strlen(report);
        if (used < sizeof(props->diagnostic_host->render_property_probe) - 1) {
            snprintf(report + used, sizeof(props->diagnostic_host->render_property_probe) - used,
                     "%simage[%s] last missing=%s (%u requests)",
                     used ? "; " : "", props->diagnostic_clip,
                     props->last_missing_property, props->missing_property_reads);
        }
    }
    if (props->diagnostic_host) {
        char operation[176];
        snprintf(operation, sizeof(operation), "clipReleaseImage %s", props->diagnostic_clip);
        nfx_trace_render(props->diagnostic_host, operation, kOfxStatOK);
        nfx_image_unregister(props->diagnostic_host, props);
    }
    nfx_props_clear(props);
    free(props);
    return kOfxStatOK;
}

static OfxStatus nfx_clip_rod(OfxImageClipHandle handle, OfxTime time, OfxRectD *bounds) {
    NfxClip *clip = (NfxClip *)handle;
    if (!clip || !clip->host || !bounds || time != clip->host->time) return kOfxStatErrBadHandle;
    NfxHost *host = clip->host;
    NfxImagePlane plane = {0};
    if (clip->output) plane = host->output;
    else if (clip->index >= 0 && clip->index < host->input_count && host->inputs) plane = host->inputs[clip->index];
    if (plane.rod[0] >= plane.rod[2] || plane.rod[1] >= plane.rod[3]) return kOfxStatFailed;
    bounds->x1 = plane.rod[0];
    bounds->y1 = plane.rod[1];
    bounds->x2 = plane.rod[2];
    bounds->y2 = plane.rod[3];
    char operation[176];
    snprintf(operation, sizeof(operation), "clipGetRegionOfDefinition %s", clip->name);
    nfx_trace_render(host, operation, kOfxStatOK);
    return kOfxStatOK;
}

static int nfx_effect_abort(OfxImageEffectHandle handle) { (void)handle; return 0; }

typedef struct NfxBuffer { void *pointer; } NfxBuffer;
static OfxStatus nfx_image_memory_alloc(OfxImageEffectHandle instance, size_t bytes, OfxImageMemoryHandle *memory) {
    (void)instance;
    if (!memory || bytes > 512ULL * 1024 * 1024) return kOfxStatErrMemory;
    NfxBuffer *buffer = malloc(sizeof(*buffer));
    if (!buffer) return kOfxStatErrMemory;
    buffer->pointer = calloc(bytes ? bytes : 1, 1);
    if (!buffer->pointer) { free(buffer); return kOfxStatErrMemory; }
    *memory = (OfxImageMemoryHandle)buffer;
    return kOfxStatOK;
}
static OfxStatus nfx_image_memory_free(OfxImageMemoryHandle memory) {
    NfxBuffer *buffer = (NfxBuffer *)memory;
    if (!buffer) return kOfxStatErrBadHandle;
    free(buffer->pointer);
    free(buffer);
    return kOfxStatOK;
}
static OfxStatus nfx_image_memory_lock(OfxImageMemoryHandle memory, void **result) {
    NfxBuffer *buffer = (NfxBuffer *)memory;
    if (!buffer || !result) return kOfxStatErrBadHandle;
    *result = buffer->pointer;
    return kOfxStatOK;
}
static OfxStatus nfx_image_memory_unlock(OfxImageMemoryHandle memory) {
    return memory ? kOfxStatOK : kOfxStatErrBadHandle;
}

const OfxImageEffectSuiteV1 nfx_image_suite = {
    nfx_effect_properties, nfx_effect_parameters, nfx_clip_define, nfx_clip_get, nfx_clip_properties,
    nfx_clip_image, nfx_clip_release, nfx_clip_rod, nfx_effect_abort,
    nfx_image_memory_alloc, nfx_image_memory_free, nfx_image_memory_lock, nfx_image_memory_unlock
};

static OfxStatus nfx_alloc(void *handle, size_t bytes, void **data) {
    (void)handle;
    if (!data || bytes > 512ULL * 1024 * 1024) return kOfxStatErrMemory;
    *data = calloc(bytes ? bytes : 1, 1);
    return *data ? kOfxStatOK : kOfxStatErrMemory;
}
static OfxStatus nfx_free(void *data) { free(data); return kOfxStatOK; }
const OfxMemorySuiteV1 nfx_memory_suite = { nfx_alloc, nfx_free };

static OfxStatus nfx_thread_run(OfxThreadFunctionV1 function, unsigned int count, void *argument) {
    if (!function || count == 0) return kOfxStatErrValue;
    for (unsigned int index = 0; index < count; ++index) function(index, count, argument);
    return kOfxStatOK;
}
static OfxStatus nfx_thread_cpus(unsigned int *count) {
    if (!count) return kOfxStatErrBadHandle;
    *count = 1;
    return kOfxStatOK;
}
static OfxStatus nfx_thread_index(unsigned int *index) {
    if (!index) return kOfxStatErrBadHandle;
    *index = 0;
    return kOfxStatOK;
}
static int nfx_thread_spawned(void) { return 0; }

typedef struct NfxMutex {
#ifdef _WIN32
    CRITICAL_SECTION value;
#else
    pthread_mutex_t value;
#endif
} NfxMutex;
static OfxStatus nfx_mutex_create(OfxMutexHandle *mutex, int count) {
    if (!mutex || count < 0) return kOfxStatErrValue;
    NfxMutex *value = calloc(1, sizeof(*value));
    if (!value) return kOfxStatErrMemory;
#ifdef _WIN32
    InitializeCriticalSection(&value->value);
#else
    pthread_mutexattr_t attributes;
    pthread_mutexattr_init(&attributes);
    pthread_mutexattr_settype(&attributes, PTHREAD_MUTEX_RECURSIVE);
    pthread_mutex_init(&value->value, &attributes);
    pthread_mutexattr_destroy(&attributes);
#endif
    for (int i = 0; i < count; ++i) {
#ifdef _WIN32
        EnterCriticalSection(&value->value);
#else
        pthread_mutex_lock(&value->value);
#endif
    }
    *mutex = (OfxMutexHandle)value;
    return kOfxStatOK;
}
static OfxStatus nfx_mutex_destroy(const OfxMutexHandle mutex) {
    NfxMutex *value = (NfxMutex *)mutex;
    if (!value) return kOfxStatErrBadHandle;
#ifdef _WIN32
    DeleteCriticalSection(&value->value);
#else
    pthread_mutex_destroy(&value->value);
#endif
    free(value);
    return kOfxStatOK;
}
static OfxStatus nfx_mutex_lock(const OfxMutexHandle mutex) {
    NfxMutex *value = (NfxMutex *)mutex;
    if (!value) return kOfxStatErrBadHandle;
#ifdef _WIN32
    EnterCriticalSection(&value->value);
    return kOfxStatOK;
#else
    return pthread_mutex_lock(&value->value) == 0 ? kOfxStatOK : kOfxStatFailed;
#endif
}
static OfxStatus nfx_mutex_unlock(const OfxMutexHandle mutex) {
    NfxMutex *value = (NfxMutex *)mutex;
    if (!value) return kOfxStatErrBadHandle;
#ifdef _WIN32
    LeaveCriticalSection(&value->value);
    return kOfxStatOK;
#else
    return pthread_mutex_unlock(&value->value) == 0 ? kOfxStatOK : kOfxStatFailed;
#endif
}
static OfxStatus nfx_mutex_try(const OfxMutexHandle mutex) {
    NfxMutex *value = (NfxMutex *)mutex;
    if (!value) return kOfxStatErrBadHandle;
#ifdef _WIN32
    return TryEnterCriticalSection(&value->value) ? kOfxStatOK : kOfxStatFailed;
#else
    return pthread_mutex_trylock(&value->value) == 0 ? kOfxStatOK : kOfxStatFailed;
#endif
}
const OfxMultiThreadSuiteV1 nfx_thread_suite = {
    nfx_thread_run, nfx_thread_cpus, nfx_thread_index, nfx_thread_spawned,
    nfx_mutex_create, nfx_mutex_destroy, nfx_mutex_lock, nfx_mutex_unlock, nfx_mutex_try
};

static OfxStatus nfx_message(void *handle, const char *type, const char *identifier, const char *format, ...) {
    (void)handle;
    (void)identifier;
    if (type && strcmp(type, "OfxMessageQuestion") == 0) return kOfxStatReplyNo;
    if (!format) return kOfxStatErrValue;
    va_list args;
    va_start(args, format);
    fprintf(stderr, "OpenFX %s: ", type ? type : "message");
    vfprintf(stderr, format, args);
    fprintf(stderr, "\n");
    va_end(args);
    return kOfxStatOK;
}
const OfxMessageSuiteV1 nfx_message_suite = { nfx_message };

static OfxStatus nfx_persistent_message(void *handle, const char *type, const char *identifier, const char *format, ...) {
    (void)identifier;
    if (!handle) return kOfxStatErrBadHandle;
    if (!format) return kOfxStatErrValue;
    NfxHost *host = (NfxHost *)handle;
    va_list args;
    va_start(args, format);
    vsnprintf(host->persistent_message, sizeof(host->persistent_message), format, args);
    va_end(args);
    fprintf(stderr, "OpenFX persistent %s: %s\n", type ? type : "message", host->persistent_message);
    return kOfxStatOK;
}

static OfxStatus nfx_clear_persistent_message(void *handle) {
    if (!handle) return kOfxStatErrBadHandle;
    ((NfxHost *)handle)->persistent_message[0] = 0;
    return kOfxStatOK;
}

const OfxMessageSuiteV2 nfx_message_suite_v2 = { nfx_message, nfx_persistent_message, nfx_clear_persistent_message };

static OfxStatus nfx_progress_start(void *instance, const char *label) { (void)label; return instance ? kOfxStatOK : kOfxStatErrBadHandle; }
static OfxStatus nfx_progress_update(void *instance, double progress) { (void)progress; return instance ? kOfxStatOK : kOfxStatErrBadHandle; }
static OfxStatus nfx_progress_end(void *instance) { return instance ? kOfxStatOK : kOfxStatErrBadHandle; }
const OfxProgressSuiteV1 nfx_progress_suite = { nfx_progress_start, nfx_progress_update, nfx_progress_end };

static OfxStatus nfx_time_get(void *instance, double *time) {
    NfxHost *host = (NfxHost *)instance;
    if (!host || !time) return kOfxStatErrBadHandle;
    *time = host->time;
    return kOfxStatOK;
}
static OfxStatus nfx_time_set(void *instance, double time) {
    NfxHost *host = (NfxHost *)instance;
    if (!host) return kOfxStatErrBadHandle;
    host->time = time;
    return kOfxStatOK;
}
static OfxStatus nfx_time_bounds(void *instance, double *first, double *last) {
    if (!instance || !first || !last) return kOfxStatErrBadHandle;
    *first = 1.0;
    *last = 100.0;
    return kOfxStatOK;
}
const OfxTimeLineSuiteV1 nfx_timeline_suite = { nfx_time_get, nfx_time_set, nfx_time_bounds };
