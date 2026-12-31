#pragma once

// Included by graphics/metal/layer.h after the encoder's native records.
_Static_assert(sizeof(PectinBytes) == 16 && _Alignof(PectinBytes) == 8 &&
               offsetof(PectinBytes, base) == 0 && offsetof(PectinBytes, bytes) == 8,
               "Desktop layer binding");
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

// Lend initialized color float4s (up to four), one origin float4 or the first
// float2 of each vertex at the candidate strides 16, 8, 24 and 32. Only complete
// records are read. Outputs are separate aligned storage, untouched on failure.
bool pectin_metal_layer_color(PectinBytes, uint32_t *);
bool pectin_metal_layer_origin(PectinBytes, PectinPoint *);
bool pectin_metal_layer_quad(PectinBytes, size_t width, size_t height, PectinLayer *);
PectinLayer pectin_metal_place_layer(PectinSource, size_t width, size_t height, PectinLayer view);

static inline bool pectin_layer_color(PectinBytes bytes, uint32_t *bgra) {
    return pectin_metal_layer_color(bytes, bgra);
}

static inline bool pectin_layer_origin(PectinBytes args, PectinPoint *point) {
    return pectin_metal_layer_origin(args, point);
}

static inline bool pectin_layer_quad(PectinBytes vertices, size_t width, size_t height, PectinLayer *result) {
    return pectin_metal_layer_quad(vertices, width, height, result);
}

static inline PectinLayer pectin_place_layer(PectinSource src, size_t width, size_t height, PectinLayer view) {
    return pectin_metal_place_layer(src, width, height, view);
}
