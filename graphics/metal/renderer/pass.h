#pragma once
#include "resources.h"
#include "packets.h"

#include "../../v3d/grid.h"
#include "../../../crates/graphics-metal/native/fixed_pass.h"

// The fixed-function pipeline uses one raster target and 64x64 tiles.
// The generic tile list occupies the first 256 bytes of the render BO.
// Keep the two streams distinct until the final submission.
enum { PECTIN_RENDER_OFFSET = 256 };

static inline PectinCommandStream pectin_stream(PectinGpuBuffer buffer, uint32_t start) {
    uint8_t *base = buffer.cpu + start;
    return (PectinCommandStream){base, base, buffer.gpuVa + start, (uint32_t)buffer.size - start};
}

static inline uint32_t pectin_stream_end(const PectinCommandStream *s) {
    return s->gpuBase + (uint32_t)(s->cur - s->base);
}

static inline void pectin_clip(PectinRenderer *ctx, uint32_t x, uint32_t y, uint32_t w, uint32_t h) {
    if (!ctx || !ctx->pass.active) return;
    const PectinFixedWindow window = pectin_metal_fixed_clip(ctx->pass.target, (PectinFixedWindow){x, y, w, h});
    PECTIN_PACKET(&ctx->pass.binning, CLIP_WINDOW,
        .clip_window_left_pixel_coordinate = window.x,
        .clip_window_bottom_pixel_coordinate = window.y,
        .clip_window_width_in_pixels = window.width,
        .clip_window_height_in_pixels = window.height);
}

static inline void pectin_binning(PectinRenderer *ctx) {
    PectinCommandStream *s = &ctx->pass.binning;
    PECTIN_PACKET(s, TILE_BINNING_MODE_CFG,
        .width_in_pixels = ctx->pass.target.width, .height_in_pixels = ctx->pass.target.height,
        .log2_tile_width = TILE_WIDTH_64_PIXELS, .log2_tile_height = TILE_HEIGHT_64_PIXELS,
        .tile_allocation_initial_block_size = TILE_ALLOCATION_INITIAL_BLOCK_SIZE_128B,
        .tile_allocation_block_size = TILE_ALLOCATION_BLOCK_SIZE_128B);
    PECTIN_PACKET(s, FLUSH_VCD_CACHE);
    PECTIN_PACKET(s, OCCLUSION_QUERY_COUNTER);
    PECTIN_PACKET(s, START_TILE_BINNING);
    PECTIN_PACKET(s, VCM_CACHE_SIZE,
        .number_of_16_vertex_batches_for_binning = 4,
        .number_of_16_vertex_batches_for_rendering = 4);
    PECTIN_PACKET(s, POINT_SIZE, .point_size = 1);
    PECTIN_PACKET(s, LINE_WIDTH, .line_width = 1);
    pectin_clip(ctx, 0, 0, ctx->pass.target.width, ctx->pass.target.height);
    PECTIN_PACKET(s, CLIPPER_XY_SCALING,
        .viewport_half_width_in_1_64th_of_pixel = 64 * pectin_half_width(ctx),
        .viewport_half_height_in_1_64th_of_pixel = 64 * -pectin_half_height(ctx));
    PECTIN_PACKET(s, CLIPPER_Z_SCALE_AND_OFFSET, .viewport_z_scale_zc_to_zs = 1);
    PECTIN_PACKET(s, CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, .maximum_zw = 1);
    PECTIN_PACKET(s, VIEWPORT_OFFSET, .fine_x = pectin_half_width(ctx), .fine_y = pectin_half_height(ctx));
}

static inline bool pectin_begin_pass(PectinRenderer *ctx, PectinRenderTarget target) {
    if (!ctx || !ctx->initialized || !pectin_valid_target(target)) return false;
    ctx->pass = (PectinRenderPass){
        .target = target,
        .active = true,
        .binning = pectin_stream(ctx->binning, 0),
        .rendering = pectin_stream(ctx->rendering, 0),
    };
    pectin_binning(ctx);
    return 1;
}

static inline uint32_t pectin_tile_list(const PectinRenderer *ctx) {
    PectinCommandStream tile = pectin_stream(ctx->rendering, 0);
    PECTIN_PACKET(&tile, TILE_COORDINATES_IMPLICIT);
    if (ctx->pass.target.load) {
        PECTIN_PACKET(&tile, LOAD_TILE_BUFFER_GENERAL,
            .buffer_to_load = RENDER_TARGET_0, .memory_format = V3D_MEMORY_FORMAT_RASTER,
            .input_image_format = V3D_OUTPUT_IMAGE_FORMAT_RGBA8, .height = ctx->pass.target.height,
            .height_in_ub_or_stride = ctx->pass.target.pitch, .address = ctx->pass.target.address);
    }
    PECTIN_PACKET(&tile, END_OF_LOADS);
    if (ctx->pass.draws) {
        PECTIN_PACKET(&tile, PRIM_LIST_FORMAT, .primitive_type = LIST_TRIANGLES);
        PECTIN_PACKET(&tile, SET_INSTANCEID);
        PECTIN_PACKET(&tile, BRANCH_TO_IMPLICIT_TILE_LIST);
    }
    PECTIN_PACKET(&tile, STORE_TILE_BUFFER_GENERAL,
        .buffer_to_store = RENDER_TARGET_0, .memory_format = V3D_MEMORY_FORMAT_RASTER,
        .output_image_format = V3D_OUTPUT_IMAGE_FORMAT_RGBA8, .height = ctx->pass.target.height,
        .height_in_ub_or_stride = ctx->pass.target.pitch, .address = ctx->pass.target.address);
    PECTIN_PACKET(&tile, CLEAR_RENDER_TARGETS);
    PECTIN_PACKET(&tile, END_OF_TILE_MARKER);
    PECTIN_PACKET(&tile, RETURN_FROM_SUB_LIST);
    return pectin_stream_end(&tile);
}

static inline void pectin_target(PectinCommandStream *s, const PectinRenderer *ctx) {
    PECTIN_PACKET(s, TILE_RENDERING_MODE_CFG_COMMON,
        .image_width_pixels = ctx->pass.target.width, .image_height_pixels = ctx->pass.target.height,
        .log2_tile_width = TILE_WIDTH_64_PIXELS, .log2_tile_height = TILE_HEIGHT_64_PIXELS,
        .number_of_render_targets = 1, .internal_depth_type = V3D_INTERNAL_TYPE_DEPTH_32F,
        .early_z_disable = !ctx->pass.target.depth, .depth_buffer_disable = !ctx->pass.target.depth,
        .early_z_test_and_update_direction = EARLY_Z_DIRECTION_LT_LE);
    PECTIN_PACKET(s, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1,
        .internal_bpp = V3D_INTERNAL_BPP_32, .stride = 32,
        .internal_type_and_clamping = V3D_RENDER_TARGET_TYPE_CLAMP_8,
        .clear_color_low_bits = ctx->pass.target.clear);
    PECTIN_PACKET(s, TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, .z_clear_value = 1);
    PECTIN_PACKET(s, TILE_LIST_INITIAL_BLOCK_SIZE,
        .size_of_first_block_in_chained_tile_lists = TILE_ALLOCATION_BLOCK_SIZE_128B,
        .use_auto_chained_tile_lists = true);
    PECTIN_PACKET(s, MULTICORE_RENDERING_TILE_LIST_SET_BASE, .address = ctx->tiles.gpuVa);
}

static inline void pectin_prime_tile(PectinCommandStream *s, bool clear) {
    PECTIN_PACKET(s, TILE_COORDINATES);
    PECTIN_PACKET(s, END_OF_LOADS);
    PECTIN_PACKET(s, STORE_TILE_BUFFER_GENERAL, .buffer_to_store = NONE);
    if (clear) PECTIN_PACKET(s, CLEAR_RENDER_TARGETS);
    PECTIN_PACKET(s, END_OF_TILE_MARKER);
}

static inline void pectin_render_list(PectinRenderer *ctx) {
    const uint32_t tile_end = pectin_tile_list(ctx);
    const PectinFixedTiles tiles = pectin_metal_fixed_tiles(ctx->pass.target);
    const uint32_t x = tiles.columns, y = tiles.rows;
    const PectinGrid grid = tiles.grid;
    PectinCommandStream *s = &ctx->pass.rendering;
    *s = pectin_stream(ctx->rendering, PECTIN_RENDER_OFFSET);
    pectin_target(s, ctx);
    PECTIN_PACKET(s, MULTICORE_RENDERING_SUPERTILE_CFG,
        .total_frame_width_in_tiles = x, .total_frame_height_in_tiles = y,
        .total_frame_width_in_supertiles = grid.columns, .total_frame_height_in_supertiles = grid.rows,
        .supertile_width_in_tiles = grid.width, .supertile_height_in_tiles = grid.height,
        .number_of_bin_tile_lists = 1);
    pectin_prime_tile(s, true);
    pectin_prime_tile(s, false);
    PECTIN_PACKET(s, FLUSH_VCD_CACHE);
    PECTIN_PACKET(s, START_ADDRESS_OF_GENERIC_TILE_LIST, .start = ctx->rendering.gpuVa, .end = tile_end);
    for (uint32_t row = 0; row < grid.rows; row++) {
        for (uint32_t col = 0; col < grid.columns; col++) {
            PECTIN_PACKET(s, SUPERTILE_COORDINATES,
                .column_number_in_supertiles = col, .row_number_in_supertiles = row);
        }
    }
    PECTIN_PACKET(s, END_OF_RENDERING);
}

static inline PectinClBatch pectin_batch(PectinRenderer *ctx) {
    PECTIN_PACKET(&ctx->pass.binning, FLUSH);
    pectin_render_list(ctx);
    return pectin_fixed_batch(ctx);
}

static inline int pectin_end_pass(PectinRenderer *ctx, uint64_t *duration) {
    if (!ctx || !ctx->pass.active) return 0;
    ctx->pass.active = 0;
    const PectinClBatch batch = pectin_batch(ctx);
    uint64_t elapsed = 0;
    uint32_t count = 1;
    if (IOConnectCallMethod(ctx->conn, PECTIN_SUBMIT_BATCH, NULL, 0, &batch, sizeof batch,
                            &elapsed, &count, NULL, NULL) != KERN_SUCCESS) return 0;
    ++ctx->stats.passes;
    ctx->stats.microseconds += elapsed;
    ctx->stats.draws += ctx->pass.draws;
    if (duration) *duration = elapsed;
    return 1;
}

// A clear outside a render pass needs only the rendering list. Keep the
// default command mapping and the GPU-only tile pool separate from the
// copyback mappings used by regular draws.
typedef struct {
    PectinGpuBuffer commands, tiles;
    bool disabled;
} PectinClearState;

static inline bool pectin_clear(PectinClearState *state, mach_port_t conn,
                                PectinRenderTarget target, double *seconds) {
    if (!conn || state->disabled || target.load || target.depth || !pectin_valid_target(target)) return false;
    if (!state->commands.cpu) {
        if (!pectin_buffer(conn, PECTIN_CREATE_BUFFER, 64 * 1024, &state->commands)) return false;
        mach_vm_address_t cpu = 0;
        mach_vm_size_t size = 0;
        if (IOConnectMapMemory64(conn, state->commands.handle, mach_task_self(),
                                 &cpu, &size, kIOMapAnywhere) != KERN_SUCCESS) return false;
        state->commands.cpu = (uint8_t *)(uintptr_t)cpu;
    }
    if (!state->tiles.handle && !pectin_buffer(conn, PECTIN_CREATE_BUFFER, 256 * 1024, &state->tiles))
        return false;

    PectinRenderer clear = {
        .rendering = state->commands, .tiles = state->tiles,
        .pass.target = target,
    };
    pectin_render_list(&clear);
    const PectinClJob job = {.rcl_start = clear.pass.rendering.gpuBase, .rcl_end = pectin_stream_end(&clear.pass.rendering)};
    pectin_buffer_action(conn, PECTIN_SYNC_BUFFER, state->commands.handle);
    uint64_t duration = 0;
    uint32_t count = 1;
    if (IOConnectCallMethod(conn, PECTIN_SUBMIT_CL, NULL, 0, &job, sizeof job,
                            &duration, &count, NULL, NULL) != KERN_SUCCESS) {
        state->disabled = true;
        return false;
    }
    if (seconds) *seconds += duration / 1e6;
    pectin_buffer_action(conn, PECTIN_SYNC_BUFFER, target.handle);
    return true;
}
