#pragma once

// Included after renderer/pass.h and the desktop pass and input declarations.
typedef struct {
    PectinRenderTarget target;
    uint32_t dependencies, draws;
    bool active;
} PectinDesktopCurrent;

enum {
    PECTIN_PASS_SKIP, PECTIN_PASS_REJECT, PECTIN_PASS_START, PECTIN_PASS_RESTART, PECTIN_PASS_APPEND
};

typedef struct {
    uint32_t window[4], alpha, step;
    bool load, blend;
} PectinDesktopPlan;

typedef struct {
    PectinLayer area;
    float rgba[4];
} PectinDesktopSolid;

_Static_assert(sizeof(PectinDesktopCurrent) == 56 && _Alignof(PectinDesktopCurrent) == 8 &&
               offsetof(PectinDesktopCurrent, target) == 0 && offsetof(PectinDesktopCurrent, dependencies) == 40 &&
               offsetof(PectinDesktopCurrent, draws) == 44 && offsetof(PectinDesktopCurrent, active) == 48,
               "Desktop pass state");
_Static_assert(sizeof(PectinDesktopPlan) == 28 && _Alignof(PectinDesktopPlan) == 4 &&
               offsetof(PectinDesktopPlan, window) == 0 && offsetof(PectinDesktopPlan, alpha) == 16 &&
               offsetof(PectinDesktopPlan, step) == 20 && offsetof(PectinDesktopPlan, load) == 24 &&
               offsetof(PectinDesktopPlan, blend) == 25, "Desktop pass plan");
_Static_assert(sizeof(PectinDesktopSolid) == 48 && _Alignof(PectinDesktopSolid) == 8 &&
               offsetof(PectinDesktopSolid, area) == 0 && offsetof(PectinDesktopSolid, rgba) == 32,
               "Solid desktop layer");

PectinDesktopPlan pectin_metal_desktop_pass(PectinDesktopCurrent, PectinRenderTarget, PectinLayer,
                                            PectinClip, uint32_t source, uint32_t alpha_offset);
PectinDesktopSolid pectin_metal_desktop_solid(PectinLayer, PectinClip, uint32_t bgra);

static inline bool pectin_desktop_draw(PectinDesktopPass *pass, PectinBitmap target,
                                       uint32_t dst, uint32_t target_handle,
                                       const PectinDesktopInput *input, uint32_t src, uint32_t source_handle,
                                       PectinLayer area, PectinClip clip) {
    PectinRenderer *ctx = pass->engine;
    PectinDesktopCurrent current = {0};
    if (pass->active && ctx && ctx->pass.active) {
        current = (PectinDesktopCurrent){ctx->pass.target, ctx->pass.dependency_count, ctx->pass.draws, true};
    }
    PectinRenderTarget output = {
        .address = dst, .handle = target_handle, .width = target.width, .height = target.height,
        .pitch = target.pitch, .clear = 0xff000000,
    };
    const PectinDesktopPlan plan = pectin_metal_desktop_pass(
        current, output, area, clip, src, input ? input->alpha_offset : 0);
    if (plan.step == PECTIN_PASS_SKIP) return true;
    if (plan.step == PECTIN_PASS_REJECT || !input) return false;
    if (plan.step == PECTIN_PASS_RESTART) pectin_desktop_flush(pass);
    if (plan.step != PECTIN_PASS_APPEND) {
        output.load = plan.load;
        if (!pectin_begin_pass(ctx, output)) return false;
        pass->active = true;
    }
    pectin_clip(ctx, plan.window[0], plan.window[1], plan.window[2], plan.window[3]);
    const PectinQuad quad = {area.x, area.y, area.width, area.height, 0, 0, 1, 1, 1, 1, 1, 1};
    const PectinBindings bindings = {(const uint32_t *)&input->constants, {src, plan.alpha}};
    return pectin_draw_quad(ctx, input->pipeline, quad, bindings, source_handle, plan.blend);
}
