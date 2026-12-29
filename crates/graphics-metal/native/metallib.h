#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint8_t *bytes;
    size_t length;
} PectinMetalMapping;

typedef struct {
    const uint8_t *bytes;
    size_t length;
    const char *origin;
} PectinMetalCode;

_Static_assert(sizeof(PectinMetalMapping) == 16 && _Alignof(PectinMetalMapping) == 8 &&
               offsetof(PectinMetalMapping, bytes) == 0 && offsetof(PectinMetalMapping, length) == 8,
               "Metal library mapping");
_Static_assert(sizeof(PectinMetalCode) == 24 && _Alignof(PectinMetalCode) == 8 &&
               offsetof(PectinMetalCode, bytes) == 0 && offsetof(PectinMetalCode, length) == 8 &&
               offsetof(PectinMetalCode, origin) == 16, "Metal AIR lookup");

// The optional name is borrowed until return. The synchronous mapper must leave
// every successful read-only mapping live for the lifetime of the plug-in.
PectinMetalCode pectin_metal_library_air(int32_t source, const char *name, PectinMetalMapping (*open)(int32_t));
