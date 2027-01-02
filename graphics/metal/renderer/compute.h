#pragma once
#include "draw.h"
#include "resources.h"

#include <broadcom/common/v3d_csd.h>

#include "../../../crates/graphics-metal/native/fixed_compute.h"

static inline bool pectin_compute(PectinRenderer *ctx, bool saxpy, PectinBindings bindings,
                                   uint32_t groups, const uint32_t handles[3], uint64_t *duration) {
    if (!ctx || !ctx->initialized || !groups) return false;
    const PectinProgram *shader = saxpy ? &pectin_cs_saxpy_f32 : &pectin_cs_fill_u32;
    const PectinFixedDispatch dispatch = {
        ctx->programs.gpuVa, groups, shader->byte_offset, shader->threads, shader->single_seg, saxpy
    };
    const PectinFixedCompute plan = pectin_metal_fixed_compute(
        pectin_fixed_stream(ctx), pectin_fixed_bindings(ctx, &bindings), pectin_fixed_range(shader), dispatch);
    if (!plan.inputs) return false;
    pectin_buffer_action(ctx->conn, PECTIN_SYNC_BUFFER, ctx->indirect.handle);
    for (unsigned i = 0; i < plan.inputs; ++i)
        if (handles[i]) pectin_buffer_action(ctx->conn, PECTIN_SYNC_BUFFER, handles[i]);
    const PectinCsdJob request = plan.job;
    uint64_t elapsed = 0;
    uint32_t count = 1;
    if (IOConnectCallMethod(ctx->conn, PECTIN_SUBMIT_CSD, NULL, 0, &request, sizeof request,
                            &elapsed, &count, NULL, NULL) != KERN_SUCCESS) return false;
    if (handles[0]) pectin_buffer_action(ctx->conn, PECTIN_SYNC_BUFFER, handles[0]);
    ++ctx->stats.dispatches;
    ctx->stats.microseconds += elapsed;
    if (duration) *duration = elapsed;
    return true;
}
