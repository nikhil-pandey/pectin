#pragma once

// Included by graphics/metal/renderer/pass.h after the renderer and job records.
bool pectin_buffer(mach_port_t, unsigned, uint64_t, PectinGpuBuffer *);
void pectin_buffer_action(mach_port_t, unsigned, uint64_t);
typedef struct {
    uint32_t x, y, width, height;
} PectinFixedWindow;

typedef struct {
    uint32_t columns, rows;
    PectinGrid grid;
} PectinFixedTiles;

typedef struct {
    uint32_t binning, rendering, indirect, vertices;
    uint32_t bcl_start, bcl_bytes, rcl_start, rcl_bytes;
    uint32_t tiles, tile_bytes, tile_state;
    uint32_t draws, vertex_bytes, dependency_count;
} PectinFixedSubmission;

_Static_assert(sizeof(PectinRenderTarget) == 40 && _Alignof(PectinRenderTarget) == 8 &&
               offsetof(PectinRenderTarget, address) == 0 && offsetof(PectinRenderTarget, handle) == 4 &&
               offsetof(PectinRenderTarget, width) == 8 && offsetof(PectinRenderTarget, height) == 16 &&
               offsetof(PectinRenderTarget, pitch) == 24 && offsetof(PectinRenderTarget, clear) == 32 &&
               offsetof(PectinRenderTarget, load) == 36 && offsetof(PectinRenderTarget, depth) == 37,
               "Fixed render target");
_Static_assert(sizeof(PectinFixedWindow) == 16 && _Alignof(PectinFixedWindow) == 4 &&
               offsetof(PectinFixedWindow, x) == 0 && offsetof(PectinFixedWindow, y) == 4 &&
               offsetof(PectinFixedWindow, width) == 8 && offsetof(PectinFixedWindow, height) == 12,
               "Fixed clip window");
_Static_assert(sizeof(PectinGrid) == 16 && _Alignof(PectinGrid) == 4 &&
               offsetof(PectinGrid, width) == 0 && offsetof(PectinGrid, height) == 4 &&
               offsetof(PectinGrid, columns) == 8 && offsetof(PectinGrid, rows) == 12, "Supertiles");
_Static_assert(sizeof(PectinFixedTiles) == 24 && _Alignof(PectinFixedTiles) == 4 &&
               offsetof(PectinFixedTiles, grid) == 8 &&
               offsetof(PectinFixedTiles, columns) == 0 && offsetof(PectinFixedTiles, rows) == 4,
               "Fixed tile dimensions");
_Static_assert(sizeof(PectinFixedSubmission) == 56 && _Alignof(PectinFixedSubmission) == 4 &&
               offsetof(PectinFixedSubmission, binning) == 0 && offsetof(PectinFixedSubmission, rendering) == 4 &&
               offsetof(PectinFixedSubmission, indirect) == 8 && offsetof(PectinFixedSubmission, vertices) == 12 &&
               offsetof(PectinFixedSubmission, bcl_start) == 16 && offsetof(PectinFixedSubmission, bcl_bytes) == 20 &&
               offsetof(PectinFixedSubmission, rcl_start) == 24 && offsetof(PectinFixedSubmission, rcl_bytes) == 28 &&
               offsetof(PectinFixedSubmission, tiles) == 32 && offsetof(PectinFixedSubmission, tile_bytes) == 36 &&
               offsetof(PectinFixedSubmission, tile_state) == 40 && offsetof(PectinFixedSubmission, draws) == 44 &&
               offsetof(PectinFixedSubmission, vertex_bytes) == 48 &&
               offsetof(PectinFixedSubmission, dependency_count) == 52, "Fixed pass submission");
_Static_assert(sizeof(PectinClJob) == 28 && _Alignof(PectinClJob) == 4 &&
               offsetof(PectinClJob, bcl_start) == 0 && offsetof(PectinClJob, bcl_end) == 4 &&
               offsetof(PectinClJob, rcl_start) == 8 && offsetof(PectinClJob, rcl_end) == 12 &&
               offsetof(PectinClJob, qma) == 16 && offsetof(PectinClJob, qms) == 20 &&
               offsetof(PectinClJob, qts) == 24, "PectinClJob");
_Static_assert(sizeof(PectinClBatch) == 180 && _Alignof(PectinClBatch) == 4 &&
               offsetof(PectinClBatch, cl) == 0 && offsetof(PectinClBatch, pre_sync_count) == 28 &&
               offsetof(PectinClBatch, post_sync_count) == 32 && offsetof(PectinClBatch, pre_sync_handles) == 36 &&
               offsetof(PectinClBatch, post_sync_handles) == 164, "PectinClBatch");
_Static_assert(sizeof(((PectinRenderPass *)0)->dependencies) == 28 * sizeof(uint32_t), "Pass dependencies");

bool pectin_valid_target(PectinRenderTarget);
PectinFixedWindow pectin_metal_fixed_clip(PectinRenderTarget, PectinFixedWindow);
PectinFixedTiles pectin_metal_fixed_tiles(PectinRenderTarget);
PectinClBatch pectin_metal_fixed_batch(PectinFixedSubmission, PectinRenderTarget, const uint32_t (*)[28]);

// The native packet writer owns both cursors. Begin-pass initializes the
// entire dependency array, which Rust borrows only for this call.
static inline PectinClBatch pectin_fixed_batch(const PectinRenderer *ctx) {
    const PectinRenderPass *pass = &ctx->pass;
    const PectinFixedSubmission submission = {
        .binning = ctx->binning.handle, .rendering = ctx->rendering.handle,
        .indirect = ctx->indirect.handle, .vertices = ctx->vertices.handle,
        .bcl_start = pass->binning.gpuBase, .bcl_bytes = (uint32_t)(pass->binning.cur - pass->binning.base),
        .rcl_start = pass->rendering.gpuBase, .rcl_bytes = (uint32_t)(pass->rendering.cur - pass->rendering.base),
        .tiles = ctx->tiles.gpuVa, .tile_bytes = (uint32_t)ctx->tiles.size, .tile_state = ctx->tile_state.gpuVa,
        .draws = pass->draws, .vertex_bytes = pass->vertex_bytes, .dependency_count = pass->dependency_count,
    };
    return pectin_metal_fixed_batch(submission, pass->target, &pass->dependencies);
}
