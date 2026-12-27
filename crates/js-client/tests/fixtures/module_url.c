// A real Node-API addon for the Linux FFI test. Resolve both functions
// through the runtime's shim, without requiring a system Node installation.
#include <string.h>

extern int node_api_get_module_file_name(void *env, const char **result);
extern int napi_create_string_utf8(void *env, const char *text, size_t length, void **result);

void *napi_register_module_v1(void *env, void *exports) {
    const char *url = NULL;
    void *value = NULL;
    if (node_api_get_module_file_name(env, &url) || !url ||
        napi_create_string_utf8(env, url, strlen(url), &value)) {
        return exports;
    }
    return value;
}
