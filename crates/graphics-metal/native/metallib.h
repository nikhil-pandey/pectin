#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    int32_t library;
    bool foreign;
} PectinMetalSource;

typedef struct {
    bool builtin, saxpy, listed;
} PectinMetalComputeName;

typedef struct {
    bool glass, needs_shader, generic, compile_now;
} PectinMetalRenderName;

typedef struct {
    const uint8_t *bytes;
    size_t length;
} PectinMetalMapping;

typedef struct {
    const uint8_t *bytes;
    size_t length;
    const char *origin;
} PectinMetalCode;

_Static_assert(sizeof(PectinMetalSource) == 8 && _Alignof(PectinMetalSource) == 4 &&
               offsetof(PectinMetalSource, library) == 0 && offsetof(PectinMetalSource, foreign) == 4,
               "Metal library origin");
_Static_assert(sizeof(PectinMetalComputeName) == 3 && _Alignof(PectinMetalComputeName) == 1 &&
               offsetof(PectinMetalComputeName, builtin) == 0 && offsetof(PectinMetalComputeName, saxpy) == 1 &&
               offsetof(PectinMetalComputeName, listed) == 2, "Metal compute function");
_Static_assert(sizeof(PectinMetalRenderName) == 4 && _Alignof(PectinMetalRenderName) == 1 &&
               offsetof(PectinMetalRenderName, glass) == 0 && offsetof(PectinMetalRenderName, needs_shader) == 1 &&
               offsetof(PectinMetalRenderName, generic) == 2 && offsetof(PectinMetalRenderName, compile_now) == 3,
               "Metal render function");
_Static_assert(sizeof(PectinMetalMapping) == 16 && _Alignof(PectinMetalMapping) == 8 &&
               offsetof(PectinMetalMapping, bytes) == 0 && offsetof(PectinMetalMapping, length) == 8,
               "Metal library mapping");
_Static_assert(sizeof(PectinMetalCode) == 24 && _Alignof(PectinMetalCode) == 8 &&
               offsetof(PectinMetalCode, bytes) == 0 && offsetof(PectinMetalCode, length) == 8 &&
               offsetof(PectinMetalCode, origin) == 16, "Metal AIR lookup");

// Borrow each NUL-terminated string until return. Only the render name is required.
PectinMetalSource pectin_metal_library_source(const char *path);
PectinMetalComputeName pectin_metal_compute_name(const char *name);
PectinMetalRenderName pectin_metal_render_name(const char *name, int32_t fragment, int32_t level);

// The optional name is borrowed until return. The synchronous mapper must leave
// every successful read-only mapping live for the lifetime of the plug-in.
PectinMetalCode pectin_metal_library_air(int32_t source, const char *name, PectinMetalMapping (*open)(int32_t));

#ifdef __OBJC__
// The loader registers these selectors from the same Objective-C image as the device.
typedef struct {
    SEL responds, bitcode, type, plugin, bytes, length, data;
} PectinMetalAirSelectors;
_Static_assert(sizeof(PectinMetalAirSelectors) == 56 && _Alignof(PectinMetalAirSelectors) == 8 &&
               offsetof(PectinMetalAirSelectors, responds) == 0 && offsetof(PectinMetalAirSelectors, bitcode) == 8 &&
               offsetof(PectinMetalAirSelectors, type) == 16 && offsetof(PectinMetalAirSelectors, plugin) == 24 &&
               offsetof(PectinMetalAirSelectors, bytes) == 32 && offsetof(PectinMetalAirSelectors, length) == 40 &&
               offsetof(PectinMetalAirSelectors, data) == 48, "Metal function and data selectors");
id pectin_metal_function_air(id function, const PectinMetalAirSelectors *);
#endif
