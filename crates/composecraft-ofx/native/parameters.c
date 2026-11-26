#include "host_internal.h"

static int nfx_is_int_type(const char *type) {
    return strcmp(type, kOfxParamTypeInteger) == 0 || strcmp(type, kOfxParamTypeBoolean) == 0 || strcmp(type, kOfxParamTypeChoice) == 0 || strcmp(type, kOfxParamTypeInteger2D) == 0 || strcmp(type, kOfxParamTypeInteger3D) == 0;
}

static int nfx_is_string_type(const char *type) {
    return strcmp(type, kOfxParamTypeString) == 0 || strcmp(type, kOfxParamTypeCustom) == 0;
}

static int nfx_parameter_dimensions(const char *type) {
    if (strcmp(type, kOfxParamTypeRGBA) == 0) return 4;
    if (strcmp(type, kOfxParamTypeRGB) == 0 || strcmp(type, kOfxParamTypeDouble3D) == 0 || strcmp(type, kOfxParamTypeInteger3D) == 0) return 3;
    if (strcmp(type, kOfxParamTypeDouble2D) == 0 || strcmp(type, kOfxParamTypeInteger2D) == 0) return 2;
    return 1;
}

static OfxStatus nfx_param_define(OfxParamSetHandle handle, const char *type, const char *name, OfxPropertySetHandle *properties) {
    NfxParamSet *set = (NfxParamSet *)handle;
    if (!set || !type || !name || strlen(name) >= 128 || strlen(type) >= 80) return kOfxStatErrBadHandle;
    for (int i = 0; i < set->count; ++i) if (strcmp(set->params[i].name, name) == 0) return kOfxStatErrExists;
    if (set->count >= 128) return kOfxStatErrMemory;
    NfxParam *param = &set->params[set->count++];
    memset(param, 0, sizeof(*param));
    param->host = set->host;
    strcpy(param->name, name);
    strcpy(param->type, type);
    nfx_props_init(&param->props);
    if (strcmp(type, kOfxParamTypeChoice) == 0) nfx_props_declare(&param->props, kOfxParamPropChoiceOption, 1);
    if (strcmp(type, kOfxParamTypePage) == 0) nfx_props_declare(&param->props, kOfxParamPropPageChild, 1);
    const char *kind = kOfxTypeParameter;
    nfx_props_set(&param->props, kOfxPropType, 1, 0, &kind);
    nfx_props_set(&param->props, kOfxParamPropType, 1, 0, &type);
    nfx_props_set(&param->props, kOfxPropName, 1, 0, &name);
    const char *hint = "";
    nfx_props_set(&param->props, kOfxParamPropHint, 1, 0, &hint);
    int enabled = 1;
    nfx_props_set(&param->props, kOfxParamPropEnabled, 3, 0, &enabled);
    if (properties) *properties = (OfxPropertySetHandle)&param->props;
    return kOfxStatOK;
}

static OfxStatus nfx_param_get(OfxParamSetHandle handle, const char *name, OfxParamHandle *param, OfxPropertySetHandle *properties) {
    NfxParamSet *set = (NfxParamSet *)handle;
    if (!set || !name) return kOfxStatErrBadHandle;
    for (int i = 0; i < set->count; ++i) {
        if (strcmp(set->params[i].name, name) != 0) continue;
        if (param) *param = (OfxParamHandle)&set->params[i];
        if (properties) *properties = (OfxPropertySetHandle)&set->params[i].props;
        return kOfxStatOK;
    }
    return kOfxStatErrUnknown;
}

static OfxStatus nfx_paramset_properties(OfxParamSetHandle handle, OfxPropertySetHandle *properties) {
    NfxParamSet *set = (NfxParamSet *)handle;
    if (!set || !properties) return kOfxStatErrBadHandle;
    *properties = (OfxPropertySetHandle)&set->props;
    return kOfxStatOK;
}

static OfxStatus nfx_param_properties(OfxParamHandle handle, OfxPropertySetHandle *properties) {
    NfxParam *param = (NfxParam *)handle;
    if (!param || !properties) return kOfxStatErrBadHandle;
    *properties = (OfxPropertySetHandle)&param->props;
    return kOfxStatOK;
}

static OfxStatus nfx_get_args(NfxParam *param, va_list arguments, double factor) {
    if (!param) return kOfxStatErrBadHandle;
    int count = nfx_parameter_dimensions(param->type);
    for (int i = 0; i < count; ++i) {
        if (nfx_is_string_type(param->type)) {
            char **destination = va_arg(arguments, char **);
            if (!destination) return kOfxStatErrBadHandle;
            const char *default_text = "";
            if (!param->text) nfx_props_get(&param->props, kOfxParamPropDefault, 1, 0, &default_text);
            *destination = param->text ? param->text : (char *)default_text;
        } else if (nfx_is_int_type(param->type)) {
            int *destination = va_arg(arguments, int *);
            if (!destination) return kOfxStatErrBadHandle;
            int value = param->integer_values[i];
            int changed = 0;
            nfx_props_get(&param->props, "ComposeCraftOfxParamChanged", 3, 0, &changed);
            if (!changed) nfx_props_get(&param->props, kOfxParamPropDefault, 3, i, &value);
            *destination = (int)((double)value * factor);
        } else {
            double *destination = va_arg(arguments, double *);
            if (!destination) return kOfxStatErrBadHandle;
            double value = param->values[i];
            int changed = 0;
            nfx_props_get(&param->props, "ComposeCraftOfxParamChanged", 3, 0, &changed);
            if (!changed) nfx_props_get(&param->props, kOfxParamPropDefault, 2, i, &value);
            *destination = value * factor;
        }
    }
    return kOfxStatOK;
}

static OfxStatus nfx_set_args(NfxParam *param, va_list arguments) {
    if (!param) return kOfxStatErrBadHandle;
    int count = nfx_parameter_dimensions(param->type);
    for (int i = 0; i < count; ++i) {
        if (nfx_is_string_type(param->type)) {
            const char *text = va_arg(arguments, const char *);
            char *replacement = nfx_strdup(text ? text : "");
            if (!replacement) return kOfxStatErrMemory;
            free(param->text);
            param->text = replacement;
        } else if (nfx_is_int_type(param->type)) param->integer_values[i] = va_arg(arguments, int);
        else param->values[i] = va_arg(arguments, double);
    }
    int changed = 1;
    nfx_props_set(&param->props, "ComposeCraftOfxParamChanged", 3, 0, &changed);
    return kOfxStatOK;
}

static OfxStatus nfx_param_get_value(OfxParamHandle handle, ...) {
    va_list arguments;
    va_start(arguments, handle);
    int status = nfx_get_args((NfxParam *)handle, arguments, 1.0);
    va_end(arguments);
    NfxParam *param = (NfxParam *)handle;
    if (param && param->host) nfx_trace_render(param->host, param->name, status);
    return status;
}

static OfxStatus nfx_param_get_time(OfxParamHandle handle, OfxTime time, ...) {
    (void)time;
    va_list arguments;
    va_start(arguments, time);
    int status = nfx_get_args((NfxParam *)handle, arguments, 1.0);
    va_end(arguments);
    NfxParam *param = (NfxParam *)handle;
    if (param && param->host) nfx_trace_render(param->host, param->name, status);
    return status;
}

static OfxStatus nfx_param_get_derivative(OfxParamHandle handle, OfxTime time, ...) {
    (void)time;
    va_list arguments;
    va_start(arguments, time);
    int status = nfx_get_args((NfxParam *)handle, arguments, 0.0);
    va_end(arguments);
    return status;
}

static OfxStatus nfx_param_get_integral(OfxParamHandle handle, OfxTime first, OfxTime last, ...) {
    va_list arguments;
    va_start(arguments, last);
    int status = nfx_get_args((NfxParam *)handle, arguments, last - first);
    va_end(arguments);
    return status;
}

static OfxStatus nfx_param_set_value(OfxParamHandle handle, ...) {
    va_list arguments;
    va_start(arguments, handle);
    int status = nfx_set_args((NfxParam *)handle, arguments);
    va_end(arguments);
    return status;
}

static OfxStatus nfx_param_set_time(OfxParamHandle handle, OfxTime time, ...) {
    (void)handle;
    (void)time;
    return kOfxStatErrUnsupported;
}

static OfxStatus nfx_param_num_keys(OfxParamHandle handle, unsigned int *count) {
    if (!handle || !count) return kOfxStatErrBadHandle;
    *count = 0;
    return kOfxStatOK;
}

static OfxStatus nfx_param_get_keytime(OfxParamHandle handle, unsigned int index, OfxTime *time) {
    (void)handle;
    (void)index;
    (void)time;
    return kOfxStatErrBadIndex;
}

static OfxStatus nfx_param_get_keyindex(OfxParamHandle handle, OfxTime time, int direction, int *index) {
    (void)handle;
    (void)time;
    (void)direction;
    if (index) *index = -1;
    return kOfxStatErrBadIndex;
}

static OfxStatus nfx_param_delete_key(OfxParamHandle handle, OfxTime time) {
    (void)handle;
    (void)time;
    return kOfxStatErrBadIndex;
}

static OfxStatus nfx_param_delete_all(OfxParamHandle handle) {
    return handle ? kOfxStatOK : kOfxStatErrBadHandle;
}

static OfxStatus nfx_param_copy(OfxParamHandle destination, OfxParamHandle source, OfxTime offset, const OfxRangeD *range) {
    (void)offset;
    (void)range;
    NfxParam *to = (NfxParam *)destination;
    NfxParam *from = (NfxParam *)source;
    if (!to || !from || strcmp(to->type, from->type) != 0) return kOfxStatErrBadHandle;
    memcpy(to->values, from->values, sizeof(to->values));
    memcpy(to->integer_values, from->integer_values, sizeof(to->integer_values));
    if (from->text) {
        char *copy = nfx_strdup(from->text);
        if (!copy) return kOfxStatErrMemory;
        free(to->text);
        to->text = copy;
    }
    return kOfxStatOK;
}

static OfxStatus nfx_param_edit_begin(OfxParamSetHandle set, const char *name) {
    (void)name;
    return set ? kOfxStatOK : kOfxStatErrBadHandle;
}

static OfxStatus nfx_param_edit_end(OfxParamSetHandle set) {
    return set ? kOfxStatOK : kOfxStatErrBadHandle;
}

const OfxParameterSuiteV1 nfx_param_suite = {
    nfx_param_define, nfx_param_get, nfx_paramset_properties, nfx_param_properties,
    nfx_param_get_value, nfx_param_get_time, nfx_param_get_derivative, nfx_param_get_integral,
    nfx_param_set_value, nfx_param_set_time,
    nfx_param_num_keys, nfx_param_get_keytime, nfx_param_get_keyindex,
    nfx_param_delete_key, nfx_param_delete_all, nfx_param_copy,
    nfx_param_edit_begin, nfx_param_edit_end
};

int nfx_set_parameter_override(NfxHost *host, const char *name, const double *numbers, int count, const char *text) {
    if (!host || !name || count < 0 || count > 4) return 0;
    for (int i = 0; i < host->parameters.count; ++i) {
        NfxParam *param = &host->parameters.params[i];
        if (strcmp(param->name, name) != 0) continue;
        int expected = nfx_parameter_dimensions(param->type);
        if (nfx_is_string_type(param->type)) {
            if (!text) return 0;
            char *replacement = nfx_strdup(text);
            if (!replacement) return 0;
            free(param->text);
            param->text = replacement;
        } else {
            if (!numbers || count != expected) return 0;
            for (int j = 0; j < expected; ++j) {
                if (nfx_is_int_type(param->type)) param->integer_values[j] = (int)numbers[j];
                else param->values[j] = numbers[j];
            }
        }
        int changed = 1;
        nfx_props_set(&param->props, "ComposeCraftOfxParamChanged", 3, 0, &changed);
        return 1;
    }
    return 0;
}

int nfx_parameter_count(NfxHost *host) { return host ? host->parameters.count : 0; }
const char *nfx_parameter_name(NfxHost *host, int index) { return host && index >= 0 && index < host->parameters.count ? host->parameters.params[index].name : NULL; }
const char *nfx_parameter_type(NfxHost *host, int index) { return host && index >= 0 && index < host->parameters.count ? host->parameters.params[index].type : NULL; }

int nfx_parameter_default_numbers(NfxHost *host, int index, double *values, int capacity) {
    if (!host || index < 0 || index >= host->parameters.count || !values || capacity < 4) return 0;
    NfxParam *param = &host->parameters.params[index];
    if (nfx_is_string_type(param->type)) return 0;
    int count = nfx_parameter_dimensions(param->type);
    for (int i = 0; i < count; ++i) {
        values[i] = 0.0;
        if (nfx_is_int_type(param->type)) {
            int value = 0;
            nfx_props_get(&param->props, kOfxParamPropDefault, 3, i, &value);
            values[i] = value;
        } else {
            double value = strcmp(param->type, kOfxParamTypeRGBA) == 0 && i == 3 ? 1.0 : 0.0;
            nfx_props_get(&param->props, kOfxParamPropDefault, 2, i, &value);
            values[i] = value;
        }
    }
    return count;
}

const char *nfx_parameter_default_text(NfxHost *host, int index) {
    if (!host || index < 0 || index >= host->parameters.count) return NULL;
    NfxParam *param = &host->parameters.params[index];
    if (!nfx_is_string_type(param->type)) return NULL;
    const char *default_text = "";
    nfx_props_get(&param->props, kOfxParamPropDefault, 1, 0, &default_text);
    return default_text;
}

int nfx_parameter_choice_count(NfxHost *host, int index) {
    if (!host || index < 0 || index >= host->parameters.count) return 0;
    const NfxParam *param = &host->parameters.params[index];
    return nfx_props_count(&param->props, kOfxParamPropChoiceOption);
}

const char *nfx_parameter_choice_option(NfxHost *host, int index, int option) {
    if (!host || index < 0 || index >= host->parameters.count) return NULL;
    const NfxParam *param = &host->parameters.params[index];
    const char *name = NULL;
    return nfx_props_get(&param->props, kOfxParamPropChoiceOption, 1, option, &name) == kOfxStatOK ? name : NULL;
}

int nfx_parameter_choice_order(NfxHost *host, int index, int option) {
    if (!host || index < 0 || index >= host->parameters.count) return option;
    const NfxParam *param = &host->parameters.params[index];
    int order = option;
    nfx_props_get(&param->props, kOfxParamPropChoiceOrder, 3, option, &order);
    return order;
}

const char *nfx_parameter_parent(NfxHost *host, int index) {
    if (!host || index < 0 || index >= host->parameters.count) return NULL;
    const NfxParam *param = &host->parameters.params[index];
    const char *parent = NULL;
    return nfx_props_get(&param->props, kOfxParamPropParent, 1, 0, &parent) == kOfxStatOK ? parent : NULL;
}

int nfx_parameter_page_child_count(NfxHost *host, int index) {
    if (!host || index < 0 || index >= host->parameters.count) return 0;
    const NfxParam *param = &host->parameters.params[index];
    return nfx_props_count(&param->props, kOfxParamPropPageChild);
}

const char *nfx_parameter_page_child(NfxHost *host, int index, int child) {
    if (!host || index < 0 || index >= host->parameters.count) return NULL;
    const NfxParam *param = &host->parameters.params[index];
    const char *name = NULL;
    return nfx_props_get(&param->props, kOfxParamPropPageChild, 1, child, &name) == kOfxStatOK ? name : NULL;
}
