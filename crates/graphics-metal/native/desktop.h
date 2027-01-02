#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "bitmap.h"
#include "fixed_geometry.h"
#include "fixed_pass.h"

// QuartzCore layer policy for the software compositor. The shader names
// and cutoffs describe the current system's draws, not a Metal convention.
typedef enum {
    PECTIN_SKIP_LAYER, PECTIN_IMAGE_LAYER, PECTIN_FILL_LAYER
} PectinLayerAction;

typedef struct {
    PectinBitmap target, source;
    PectinLayer area;
    size_t x, y, samples;
    bool bound, surface, origin, quad;
    const char *shader;
} PectinDesktopLayer;

_Static_assert(sizeof(PectinBitmap) == 48 && _Alignof(PectinBitmap) == 8 &&
               offsetof(PectinBitmap, base) == 0 && offsetof(PectinBitmap, pitch) == 8 &&
               offsetof(PectinBitmap, length) == 16 && offsetof(PectinBitmap, width) == 24 &&
               offsetof(PectinBitmap, height) == 32 && offsetof(PectinBitmap, format) == 40,
               "Desktop bitmap");
_Static_assert(sizeof(PectinCoverage) == 24 && _Alignof(PectinCoverage) == 8 &&
               offsetof(PectinCoverage, base) == 0 && offsetof(PectinCoverage, pitch) == 8 &&
               offsetof(PectinCoverage, length) == 16, "Desktop coverage");
_Static_assert(sizeof(PectinDesktopLayer) == 168 && _Alignof(PectinDesktopLayer) == 8 &&
               offsetof(PectinDesktopLayer, target) == 0 && offsetof(PectinDesktopLayer, source) == 48 &&
               offsetof(PectinDesktopLayer, area) == 96 && offsetof(PectinDesktopLayer, x) == 128 &&
               offsetof(PectinDesktopLayer, y) == 136 && offsetof(PectinDesktopLayer, samples) == 144 &&
               offsetof(PectinDesktopLayer, bound) == 152 && offsetof(PectinDesktopLayer, surface) == 153 &&
               offsetof(PectinDesktopLayer, origin) == 154 && offsetof(PectinDesktopLayer, quad) == 155 &&
               offsetof(PectinDesktopLayer, shader) == 160, "Desktop layer");
_Static_assert(sizeof(PectinLayerAction) == 4 && PECTIN_SKIP_LAYER == 0 && PECTIN_IMAGE_LAYER == 1 &&
               PECTIN_FILL_LAYER == 2, "Desktop layer action");

// Shader names may be null. Lend each non-null NUL-terminated name until return.
bool pectin_metal_desktop_size(size_t width, size_t height);
bool pectin_metal_fill_shader(const char *name);
PectinLayerAction pectin_metal_desktop_action(PectinDesktopLayer);

// Unsupported formats leave the output untouched. Only the integer
// difference of the source and alpha addresses is needed for planar XR.
typedef struct {
    int32_t pipeline;
    uint32_t alpha_offset, width, height, pitch, flags, alpha_pitch;
} PectinDesktopInput;

_Static_assert(sizeof(PectinDesktopInput) == 28 && _Alignof(PectinDesktopInput) == 4 &&
               offsetof(PectinDesktopInput, pipeline) == 0 && offsetof(PectinDesktopInput, alpha_offset) == 4 &&
               offsetof(PectinDesktopInput, width) == 8 && offsetof(PectinDesktopInput, height) == 12 &&
               offsetof(PectinDesktopInput, pitch) == 16 && offsetof(PectinDesktopInput, flags) == 20 &&
               offsetof(PectinDesktopInput, alpha_pitch) == 24, "Desktop quad uniforms");

_Static_assert(PECTIN_QUAD_BGRA == 1 && PECTIN_QUAD_HALF == 2 && PECTIN_QUAD_XR == 3 && PECTIN_QUAD_MASK == 4,
               "Desktop fixed shader slots");

typedef struct {
    PectinRenderer *engine;
    bool active;
    uint64_t elapsed;
} PectinDesktopPass;

typedef struct {
    PectinLayer area;
    float rgba[4];
} PectinDesktopSolid;

_Static_assert(sizeof(PectinDesktopPass) == 24 && _Alignof(PectinDesktopPass) == 8 &&
               offsetof(PectinDesktopPass, engine) == 0 && offsetof(PectinDesktopPass, active) == 8 &&
               offsetof(PectinDesktopPass, elapsed) == 16, "Desktop pass");
_Static_assert(sizeof(PectinDesktopSolid) == 48 && _Alignof(PectinDesktopSolid) == 8 &&
               offsetof(PectinDesktopSolid, area) == 0 && offsetof(PectinDesktopSolid, rgba) == 32,
               "Solid desktop layer");

PectinDesktopSolid pectin_metal_desktop_solid(PectinLayer, PectinClip, uint32_t bgra);
bool pectin_desktop_input(PectinDesktopInput *, PectinBitmap, PectinCoverage, PectinBitmap, PectinLayer);
void pectin_desktop_flush(PectinDesktopPass *);
bool pectin_desktop_draw(PectinDesktopPass *, PectinBitmap, uint32_t dst, uint32_t target_handle,
                         const PectinDesktopInput *, uint32_t src, uint32_t source_handle, PectinLayer, PectinClip);
