#pragma once

// Included by device.m after the compact vertex definitions.
// Color pitch is in words. The separate depth allocation has no row padding.
typedef struct {
    uint8_t *color;
    size_t color_bytes;
    float *depth;
    size_t depth_bytes;
    size_t width, height, pitch;
} PectinRasterTarget;

typedef struct {
    const uint8_t *vertices;
    size_t vertex_bytes;
    const uint8_t *lighting;
    size_t lighting_bytes;
    size_t first, count;
    bool cull, has_lighting, fresh_depth;
} PectinRasterDraw;

_Static_assert(sizeof(PectinVertex) == 40 && _Alignof(PectinVertex) == 4 &&
               offsetof(PectinVertex, x) == 0 && offsetof(PectinVertex, y) == 4 && offsetof(PectinVertex, z) == 8 &&
               offsetof(PectinVertex, nx) == 12 && offsetof(PectinVertex, ny) == 16 && offsetof(PectinVertex, nz) == 20 &&
               offsetof(PectinVertex, r) == 24 && offsetof(PectinVertex, g) == 28 &&
               offsetof(PectinVertex, b) == 32 && offsetof(PectinVertex, a) == 36, "Compact vertex");
_Static_assert(sizeof(PectinLighting) == 80 && _Alignof(PectinLighting) == 4 &&
               offsetof(PectinLighting, mvp) == 0 && offsetof(PectinLighting, lightDir) == 64,
               "Compact vertex lighting");
_Static_assert(sizeof(PectinRasterTarget) == 56 && _Alignof(PectinRasterTarget) == 8 &&
               offsetof(PectinRasterTarget, color) == 0 && offsetof(PectinRasterTarget, color_bytes) == 8 &&
               offsetof(PectinRasterTarget, depth) == 16 && offsetof(PectinRasterTarget, depth_bytes) == 24 &&
               offsetof(PectinRasterTarget, width) == 32 && offsetof(PectinRasterTarget, height) == 40 &&
               offsetof(PectinRasterTarget, pitch) == 48, "CPU raster target");
_Static_assert(sizeof(PectinRasterDraw) == 56 && _Alignof(PectinRasterDraw) == 8 &&
               offsetof(PectinRasterDraw, vertices) == 0 && offsetof(PectinRasterDraw, vertex_bytes) == 8 &&
               offsetof(PectinRasterDraw, lighting) == 16 && offsetof(PectinRasterDraw, lighting_bytes) == 24 &&
               offsetof(PectinRasterDraw, first) == 32 && offsetof(PectinRasterDraw, count) == 40 &&
               offsetof(PectinRasterDraw, cull) == 48 && offsetof(PectinRasterDraw, has_lighting) == 49 &&
               offsetof(PectinRasterDraw, fresh_depth) == 50, "CPU raster input");

size_t pectin_metal_raster_depth_bytes(size_t width, size_t height);
uint32_t pectin_metal_raster_clear(float r, float g, float b, float a);

// Lend an exclusive aligned depth allocation, writable color rows and readable
// initialized input records for this call. Only a new allocation uses fresh_depth.
// The encoder retains and synchronizes every binding.
void pectin_metal_raster_draw(PectinRasterTarget, PectinRasterDraw);
