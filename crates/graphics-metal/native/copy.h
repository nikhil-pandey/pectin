#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t source_size[2], target_size[2], source_origin[2], target_origin[2], extent[2];
    size_t source_pixel, target_pixel;
} PectinCopyBlit;

enum { PectinCopyReject, PectinCopyEmpty, PectinCopyDraw };

typedef struct {
    int32_t area[4]; /* x, y, width, height */
    float uv[4], clamp[4];
    int32_t edge, blend;
} PectinCopyQuad;

typedef struct {
    uint32_t action;
    PectinCopyQuad quad;
} PectinCopyBlitPlan;

typedef struct {
    int32_t source, target;
    bool tint;
} PectinCopySurfaces;

typedef struct {
    int32_t clip[4];
    float clamp[4];
    int32_t format, edge, blend;
    uint32_t count;
    bool colors;
} PectinCopyPlan;

_Static_assert(sizeof(PectinCopyBlit) == 96 && _Alignof(PectinCopyBlit) == 8 &&
               offsetof(PectinCopyBlit, source_size) == 0 && offsetof(PectinCopyBlit, target_size) == 16 &&
               offsetof(PectinCopyBlit, source_origin) == 32 && offsetof(PectinCopyBlit, target_origin) == 48 &&
               offsetof(PectinCopyBlit, extent) == 64 && offsetof(PectinCopyBlit, source_pixel) == 80 &&
               offsetof(PectinCopyBlit, target_pixel) == 88, "WindowServer texture blit");
_Static_assert(sizeof(PectinCopyQuad) == 56 && _Alignof(PectinCopyQuad) == 4 &&
               offsetof(PectinCopyQuad, area) == 0 && offsetof(PectinCopyQuad, uv) == 16 &&
               offsetof(PectinCopyQuad, clamp) == 32 && offsetof(PectinCopyQuad, edge) == 48 &&
               offsetof(PectinCopyQuad, blend) == 52, "WindowServer copy quad");
_Static_assert(sizeof(PectinCopyBlitPlan) == 60 && _Alignof(PectinCopyBlitPlan) == 4 &&
               offsetof(PectinCopyBlitPlan, action) == 0 && offsetof(PectinCopyBlitPlan, quad) == 4,
               "WindowServer clipped blit");
_Static_assert(sizeof(PectinCopySurfaces) == 12 && _Alignof(PectinCopySurfaces) == 4 &&
               offsetof(PectinCopySurfaces, source) == 0 && offsetof(PectinCopySurfaces, target) == 4 &&
               offsetof(PectinCopySurfaces, tint) == 8, "WindowServer copy formats");
_Static_assert(sizeof(PectinCopyPlan) == 52 && _Alignof(PectinCopyPlan) == 4 &&
               offsetof(PectinCopyPlan, clip) == 0 && offsetof(PectinCopyPlan, clamp) == 16 &&
               offsetof(PectinCopyPlan, format) == 32 && offsetof(PectinCopyPlan, edge) == 36 &&
               offsetof(PectinCopyPlan, blend) == 40 && offsetof(PectinCopyPlan, count) == 44 &&
               offsetof(PectinCopyPlan, colors) == 48, "WindowServer copy fields");

PectinCopyBlitPlan pectin_metal_copy_blit(PectinCopyBlit);

/* Supply exclusive storage for six vertices per rectangle. A quad writes
 * one rectangle. Damage copies read 1..RV_SD_MAX_RECTS initialized rectangles
 * from separate storage. No address is retained after the call. */
struct mfws_vertex;
PectinCopyPlan pectin_metal_copy_quad(PectinCopySurfaces, PectinCopyQuad, struct mfws_vertex *);
PectinCopyPlan pectin_metal_copy_rects(PectinCopySurfaces, size_t width, size_t height,
                                       const int32_t (*)[4], size_t count, struct mfws_vertex *);
