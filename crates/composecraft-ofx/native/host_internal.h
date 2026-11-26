#ifndef COMPOSECRAFT_OFX_HOST_INTERNAL_H
#define COMPOSECRAFT_OFX_HOST_INTERNAL_H
#include "ofxImageEffect.h"
#include "ofxParam.h"
#include "ofxMemory.h"
#include "ofxMultiThread.h"
#include "ofxMessage.h"
#include "ofxProgress.h"
#include "ofxTimeLine.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <stdarg.h>
#include <stdint.h>

static inline char *nfx_strdup(const char *value) {
    size_t length = strlen(value) + 1;
    char *copy = malloc(length);
    if (copy) memcpy(copy, value, length);
    return copy;
}

typedef struct NfxValue {
    char *text;
    double real;
    int integer;
    void *pointer;
} NfxValue;
typedef struct NfxProperty {
    char *name;
    NfxValue *values;
    int count;
    int capacity;
    int type;
} NfxProperty;
typedef struct NfxProps {
    uint32_t magic;
    NfxProperty *items;
    int count;
    int capacity;
    int heap_allocated;
    char last_missing_property[160];
    unsigned int missing_property_reads;
    struct NfxHost *diagnostic_host;
    char diagnostic_clip[128];
} NfxProps;
typedef struct NfxParam {
    struct NfxHost *host;
    char name[128];
    char type[80];
    NfxProps props;
    double values[4];
    int integer_values[3];
    char *text;
} NfxParam;
typedef struct NfxHost NfxHost;
#define NFX_MAX_LIVE_IMAGES 128
typedef struct NfxParamSet {
    NfxProps props;
    NfxParam params[128];
    int count;
    NfxHost *host;
} NfxParamSet;
typedef struct NfxImagePlane {
    float *pixels;
    int x1;
    int y1;
    int x2;
    int y2;
    int rod[4];
    int row_bytes;
} NfxImagePlane;
typedef struct NfxClip {
    NfxProps props;
    char name[128];
    NfxHost *host;
    int index;
    int output;
    int components;
} NfxClip;
struct NfxHost {
    OfxHost interface;
    NfxProps host_props;
    NfxProps effect_props;
    NfxParamSet parameters;
    NfxClip clips[32];
    int clips_count;
    int input_count;
    int width;
    int height;
    double time;
    unsigned long long image_generation;
    NfxImagePlane *inputs;
    NfxImagePlane output;
    const OfxPlugin *plugin;
    char context[80];
    char error[1024];
    char persistent_message[512];
    char render_property_probe[768];
    char render_suite_trace[768];
    char render_image_last_read[256];
    char render_image_last_failure[256];
    char render_image_first_failure[256];
    char render_image_access_history[2048];
    unsigned int render_image_failed_reads;
    NfxProps *live_images[NFX_MAX_LIVE_IMAGES];
    unsigned int live_image_count;
    unsigned int render_reclaimed_images;
    char missing_suite[128];
    int missing_suite_version;
    int loaded;
    int created;
};
#define NFX_MAGIC 0x4e465850u
void nfx_props_init(NfxProps *props);
void nfx_props_clear(NfxProps *props);
int nfx_props_declare(NfxProps *props, const char *name, int type);
int nfx_props_set(NfxProps *props, const char *name, int type, int index, const void *value);
int nfx_props_get(const NfxProps *props, const char *name, int type, int index, void *value);
int nfx_props_count(const NfxProps *props, const char *name);
void nfx_props_clone(NfxProps *target, const NfxProps *source);
void nfx_init_defaults(NfxHost *host);
void nfx_update_frame_properties(NfxHost *host);
void nfx_set_error(NfxHost *host, const char *message);
void nfx_trace_render(NfxHost *host, const char *operation, int status);
void nfx_trace_image_property(const NfxProps *props, const char *name, const char *operation, int index, int status);
void nfx_image_unregister(NfxHost *host, NfxProps *props);
unsigned int nfx_image_reclaim(NfxHost *host);
const char *nfx_component_name(int channels);
extern const OfxPropertySuiteV1 nfx_property_suite;
extern const OfxImageEffectSuiteV1 nfx_image_suite;
extern const OfxParameterSuiteV1 nfx_param_suite;
extern const OfxMemorySuiteV1 nfx_memory_suite;
extern const OfxMultiThreadSuiteV1 nfx_thread_suite;
extern const OfxMessageSuiteV1 nfx_message_suite;
extern const OfxMessageSuiteV2 nfx_message_suite_v2;
extern const OfxProgressSuiteV1 nfx_progress_suite;
extern const OfxTimeLineSuiteV1 nfx_timeline_suite;
#endif
