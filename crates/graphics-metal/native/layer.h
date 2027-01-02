#pragma once

#include "bitmap.h"

typedef struct {
    const uint8_t *base;
    size_t bytes;
} PectinBytes;

typedef struct {
    PectinBytes slots[16];
    PectinBytes first;
    uint32_t mask;
} PectinArguments;

typedef struct { float x, y; } PectinPoint;

// The destination viewport limits placement only when there is no
// geometry. A scissor clips a layer after its position is known.
typedef struct {
    size_t width, height, format;
    size_t x, y;
    bool positioned, offscreen, constrained;
} PectinSource;

_Static_assert(sizeof(PectinBytes) == 16 && _Alignof(PectinBytes) == 8 &&
               offsetof(PectinBytes, base) == 0 && offsetof(PectinBytes, bytes) == 8,
               "Desktop layer binding");
_Static_assert(sizeof(PectinArguments) == 280 && _Alignof(PectinArguments) == 8 &&
               offsetof(PectinArguments, slots) == 0 && offsetof(PectinArguments, first) == 256 &&
               offsetof(PectinArguments, mask) == 272, "Desktop arguments");
_Static_assert(sizeof(PectinLayer) == 32 && _Alignof(PectinLayer) == 8 &&
               offsetof(PectinLayer, x) == 0 && offsetof(PectinLayer, y) == 8 &&
               offsetof(PectinLayer, width) == 16 && offsetof(PectinLayer, height) == 24,
               "Desktop layer rectangle");
_Static_assert(sizeof(PectinPoint) == 8 && _Alignof(PectinPoint) == 4 &&
               offsetof(PectinPoint, x) == 0 && offsetof(PectinPoint, y) == 4,
               "Desktop layer origin");
_Static_assert(sizeof(PectinSource) == 48 && _Alignof(PectinSource) == 8 &&
               offsetof(PectinSource, width) == 0 && offsetof(PectinSource, height) == 8 &&
               offsetof(PectinSource, format) == 16 && offsetof(PectinSource, x) == 24 &&
               offsetof(PectinSource, y) == 32 && offsetof(PectinSource, positioned) == 40 &&
               offsetof(PectinSource, offscreen) == 41 && offsetof(PectinSource, constrained) == 42,
               "Desktop layer source");

// Bind one of 16 encoder slots. Inline data occupies the first eight slots.
// Lend the initialized collector exclusively. The owner retains all bindings.
void pectin_metal_argument(PectinArguments *args, uint32_t index, PectinBytes bytes, bool immediate);

// Lend initialized color float4s (up to four), one origin float4 or the first
// float2 of each vertex at the candidate strides 16, 8, 24 and 32. Only complete
// records are read. Outputs are separate aligned storage, untouched on failure.
bool pectin_metal_layer_color(PectinBytes, uint32_t *);
bool pectin_metal_layer_origin(PectinBytes, PectinPoint *);
bool pectin_metal_layer_quad(PectinBytes, size_t width, size_t height, PectinLayer *);
PectinLayer pectin_metal_place_layer(PectinSource, size_t width, size_t height, PectinLayer view);
