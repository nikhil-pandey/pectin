#pragma once
#include "../../crates/graphics-metal/native/desktop.h"
#include "../../crates/graphics-metal/native/fixed_geometry.h"
#include "../../crates/graphics-metal/native/fixed_pass.h"

// A fixed compositor pass can accumulate quads until its target changes
// or the pre-sync list needs room for another group of buffer handles.
typedef struct {
    int pipeline;
    uint32_t alpha_offset;
    PectinQuadUniforms constants;
} PectinDesktopInput;

_Static_assert(PECTIN_QUAD_BGRA == 1 && PECTIN_QUAD_HALF == 2 && PECTIN_QUAD_XR == 3 && PECTIN_QUAD_MASK == 4,
               "Desktop fixed shader slots");

static inline bool pectin_desktop_input(PectinDesktopInput *input, PectinBitmap src,
                                        PectinCoverage alpha, PectinBitmap dst, PectinLayer area) {
    const PectinMetalDesktopQuad plan = pectin_metal_desktop_quad(src, alpha, dst, area);
    if (plan.pipeline < 0) return false;
    *input = (PectinDesktopInput){
        .pipeline = plan.pipeline, .alpha_offset = plan.alpha_offset,
        .constants = {.w = plan.width, .h = plan.height, .pitchU32 = plan.pitch,
                      .flags = plan.flags, .pitch1Bytes = plan.alpha_pitch}
    };
    return true;
}

typedef struct {
    PectinRenderer *engine;
    bool active;
    uint64_t elapsed;
} PectinDesktopPass;

static inline void pectin_desktop_flush(PectinDesktopPass *pass) {
    if (!pass->active || !pass->engine->pass.active) return;
    uint64_t time = 0;
    if (pectin_end_pass(pass->engine, &time)) pass->elapsed += time;
    pass->active = false;
}

#include "../../crates/graphics-metal/native/desktop_pass.h"
