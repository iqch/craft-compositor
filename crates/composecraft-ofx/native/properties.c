#include "host_internal.h"

void nfx_props_init(NfxProps *props) {
    memset(props, 0, sizeof(*props));
    props->magic = NFX_MAGIC;
}

void nfx_props_clear(NfxProps *props) {
    if (!props || props->magic != NFX_MAGIC) return;
    for (int i = 0; i < props->count; ++i) {
        NfxProperty *property = &props->items[i];
        free(property->name);
        for (int j = 0; j < property->count; ++j) free(property->values[j].text);
        free(property->values);
    }
    free(props->items);
    nfx_props_init(props);
}

static NfxProperty *nfx_find(const NfxProps *props, const char *name) {
    if (!props || props->magic != NFX_MAGIC || !name) return NULL;
    for (int i = 0; i < props->count; ++i) if (strcmp(props->items[i].name, name) == 0) return &props->items[i];
    return NULL;
}

static NfxProperty *nfx_ensure(NfxProps *props, const char *name, int type) {
    NfxProperty *found = nfx_find(props, name);
    if (found) return found;
    if (!props || props->magic != NFX_MAGIC || !name || strlen(name) > 255 || props->count >= 512) return NULL;
    if (props->count >= props->capacity) {
        int capacity = props->capacity ? props->capacity * 2 : 16;
        NfxProperty *items = realloc(props->items, (size_t)capacity * sizeof(*items));
        if (!items) return NULL;
        props->items = items;
        props->capacity = capacity;
    }
    NfxProperty *item = &props->items[props->count];
    memset(item, 0, sizeof(*item));
    item->name = nfx_strdup(name);
    if (!item->name) return NULL;
    item->type = type;
    props->count++;
    return item;
}

int nfx_props_declare(NfxProps *props, const char *name, int type) {
    if (type < 1 || type > 4) return kOfxStatErrValue;
    NfxProperty *property = nfx_ensure(props, name, type);
    if (!property) return kOfxStatErrMemory;
    return property->type == type ? kOfxStatOK : kOfxStatErrValue;
}

int nfx_props_set(NfxProps *props, const char *name, int type, int index, const void *value) {
    if (index < 0 || index >= 1024 || !value) return kOfxStatErrBadIndex;
    NfxProperty *property = nfx_ensure(props, name, type);
    if (!property) return kOfxStatErrMemory;
    if (property->type != type) return kOfxStatErrValue;
    if (index >= property->capacity) {
        int capacity = property->capacity ? property->capacity : 4;
        while (capacity <= index) capacity *= 2;
        NfxValue *values = realloc(property->values, (size_t)capacity * sizeof(*values));
        if (!values) return kOfxStatErrMemory;
        memset(values + property->capacity, 0, (size_t)(capacity - property->capacity) * sizeof(*values));
        property->values = values;
        property->capacity = capacity;
    }
    if (index >= property->count) property->count = index + 1;
    NfxValue *slot = &property->values[index];
    if (type == 1) {
        const char *text = *(const char *const *)value;
        char *replacement = nfx_strdup(text ? text : "");
        if (!replacement) return kOfxStatErrMemory;
        free(slot->text);
        slot->text = replacement;
    } else if (type == 2) slot->real = *(const double *)value;
    else if (type == 3) slot->integer = *(const int *)value;
    else if (type == 4) slot->pointer = *(void *const *)value;
    else return kOfxStatErrValue;
    return kOfxStatOK;
}

static void nfx_note_missing(const NfxProps *props, const char *name) {
    if (!props || props->magic != NFX_MAGIC || !name) return;
    NfxProps *mutable_props = (NfxProps *)props;
    mutable_props->missing_property_reads++;
    snprintf(mutable_props->last_missing_property, sizeof(mutable_props->last_missing_property), "%s", name);
}

void nfx_trace_image_property(const NfxProps *props, const char *name, const char *operation, int index, int status) {
    if (!props || props->magic != NFX_MAGIC || !props->diagnostic_host || !name || !operation) return;
    NfxHost *host = props->diagnostic_host;
    snprintf(host->render_image_last_read, sizeof(host->render_image_last_read), "%s.%s %s[%d] status=%d", props->diagnostic_clip, name, operation, index, status);
    size_t used = strlen(host->render_image_access_history);
    if (used < sizeof(host->render_image_access_history) - 192) {
        snprintf(host->render_image_access_history + used, sizeof(host->render_image_access_history) - used, "%s%.145s", used ? " > " : "", host->render_image_last_read);
    }
    if (status != kOfxStatOK) {
        snprintf(host->render_image_last_failure, sizeof(host->render_image_last_failure), "%s", host->render_image_last_read);
        if (host->render_image_failed_reads == 0) snprintf(host->render_image_first_failure, sizeof(host->render_image_first_failure), "%s", host->render_image_last_read);
        host->render_image_failed_reads++;
    }
}

int nfx_props_get(const NfxProps *props, const char *name, int type, int index, void *value) {
    int status = kOfxStatOK;
    if (!value) status = kOfxStatErrBadHandle;
    else {
        NfxProperty *property = nfx_find(props, name);
        if (!property) { nfx_note_missing(props, name); status = kOfxStatErrUnknown; }
        else if (property->type != type) status = kOfxStatErrValue;
        else if (index < 0 || index >= property->count) status = kOfxStatErrBadIndex;
        else {
            NfxValue *slot = &property->values[index];
            if (type == 1) *(const char **)value = slot->text ? slot->text : "";
            else if (type == 2) *(double *)value = slot->real;
            else if (type == 3) *(int *)value = slot->integer;
            else if (type == 4) *(void **)value = slot->pointer;
            else status = kOfxStatErrValue;
        }
    }
    nfx_trace_image_property(props, name ? name : "(null)", type == 1 ? "string" : type == 2 ? "double" : type == 3 ? "int" : type == 4 ? "pointer" : "unknown", index, status);
    return status;
}

int nfx_props_count(const NfxProps *props, const char *name) {
    NfxProperty *property = nfx_find(props, name);
    return property ? property->count : -1;
}

void nfx_props_clone(NfxProps *target, const NfxProps *source) {
    nfx_props_init(target);
    if (!source || source->magic != NFX_MAGIC) return;
    for (int i = 0; i < source->count; ++i) {
        NfxProperty *property = &source->items[i];
        nfx_props_declare(target, property->name, property->type);
        for (int j = 0; j < property->count; ++j) {
            NfxValue *value = &property->values[j];
            if (property->type == 1) { const char *text = value->text; nfx_props_set(target, property->name, 1, j, &text); }
            else if (property->type == 2) nfx_props_set(target, property->name, 2, j, &value->real);
            else if (property->type == 3) nfx_props_set(target, property->name, 3, j, &value->integer);
            else if (property->type == 4) nfx_props_set(target, property->name, 4, j, &value->pointer);
        }
    }
}

static OfxStatus nfx_set_pointer(OfxPropertySetHandle handle, const char *name, int index, void *value) { return nfx_props_set((NfxProps *)handle, name, 4, index, &value); }
static OfxStatus nfx_set_string(OfxPropertySetHandle handle, const char *name, int index, const char *value) { return nfx_props_set((NfxProps *)handle, name, 1, index, &value); }
static OfxStatus nfx_set_double(OfxPropertySetHandle handle, const char *name, int index, double value) { return nfx_props_set((NfxProps *)handle, name, 2, index, &value); }
static OfxStatus nfx_set_int(OfxPropertySetHandle handle, const char *name, int index, int value) { return nfx_props_set((NfxProps *)handle, name, 3, index, &value); }
static OfxStatus nfx_get_pointer(OfxPropertySetHandle handle, const char *name, int index, void **value) { return nfx_props_get((NfxProps *)handle, name, 4, index, value); }
static OfxStatus nfx_get_string(OfxPropertySetHandle handle, const char *name, int index, const char **value) { return nfx_props_get((NfxProps *)handle, name, 1, index, value); }
static OfxStatus nfx_get_double(OfxPropertySetHandle handle, const char *name, int index, double *value) { return nfx_props_get((NfxProps *)handle, name, 2, index, value); }
static OfxStatus nfx_get_int(OfxPropertySetHandle handle, const char *name, int index, int *value) { return nfx_props_get((NfxProps *)handle, name, 3, index, value); }

static OfxStatus nfx_set_pointers(OfxPropertySetHandle handle, const char *name, int count, void *const *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_set_pointer(handle, name, i, values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_set_strings(OfxPropertySetHandle handle, const char *name, int count, const char *const *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_set_string(handle, name, i, values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_set_doubles(OfxPropertySetHandle handle, const char *name, int count, const double *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_set_double(handle, name, i, values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_set_ints(OfxPropertySetHandle handle, const char *name, int count, const int *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_set_int(handle, name, i, values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_get_pointers(OfxPropertySetHandle handle, const char *name, int count, void **values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_get_pointer(handle, name, i, &values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_get_strings(OfxPropertySetHandle handle, const char *name, int count, const char **values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_get_string(handle, name, i, &values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_get_doubles(OfxPropertySetHandle handle, const char *name, int count, double *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_get_double(handle, name, i, &values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_get_ints(OfxPropertySetHandle handle, const char *name, int count, int *values) {
    if (!values || count < 0) return kOfxStatErrBadHandle;
    for (int i = 0; i < count; ++i) { int status = nfx_get_int(handle, name, i, &values[i]); if (status) return status; }
    return kOfxStatOK;
}
static OfxStatus nfx_reset(OfxPropertySetHandle handle, const char *name) {
    NfxProps *props = (NfxProps *)handle;
    if (!props || props->magic != NFX_MAGIC) return kOfxStatErrBadHandle;
    for (int i = 0; i < props->count; ++i) {
        if (strcmp(props->items[i].name, name) != 0) continue;
        NfxProperty *property = &props->items[i];
        for (int j = 0; j < property->count; ++j) free(property->values[j].text);
        free(property->values);
        if (strcmp(name, kOfxImageEffectPropSupportedContexts) == 0 ||
            strcmp(name, kOfxImageEffectPropSupportedPixelDepths) == 0 ||
            strcmp(name, kOfxImageEffectPropClipPreferencesSlaveParam) == 0 ||
            strcmp(name, kOfxParamPropChoiceOption) == 0 ||
            strcmp(name, kOfxParamPropPageChild) == 0 ||
            strcmp(name, kOfxPluginPropParamPageOrder) == 0) {
            property->values = NULL;
            property->count = 0;
            property->capacity = 0;
            return kOfxStatOK;
        }
        free(property->name);
        memmove(property, property + 1, (size_t)(props->count - i - 1) * sizeof(*property));
        props->count--;
        return kOfxStatOK;
    }
    return kOfxStatErrUnknown;
}
static OfxStatus nfx_dimension(OfxPropertySetHandle handle, const char *name, int *count) {
    NfxProps *props = (NfxProps *)handle;
    if (!count) { nfx_trace_image_property(props, name ? name : "(null)", "dimension", 0, kOfxStatErrBadHandle); return kOfxStatErrBadHandle; }
    int dimension = nfx_props_count(props, name);
    if (dimension < 0) nfx_note_missing(props, name);
    *count = dimension < 0 ? 0 : dimension;
    int status = dimension < 0 ? kOfxStatErrUnknown : kOfxStatOK;
    nfx_trace_image_property(props, name ? name : "(null)", "dimension", 0, status);
    return status;
}

const OfxPropertySuiteV1 nfx_property_suite = {
    nfx_set_pointer, nfx_set_string, nfx_set_double, nfx_set_int,
    nfx_set_pointers, nfx_set_strings, nfx_set_doubles, nfx_set_ints,
    nfx_get_pointer, nfx_get_string, nfx_get_double, nfx_get_int,
    nfx_get_pointers, nfx_get_strings, nfx_get_doubles, nfx_get_ints,
    nfx_reset, nfx_dimension
};
