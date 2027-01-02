#pragma once

#include "../../../graphics/metal/renderer/context.h"
#include "../../../graphics/metal/renderer/packets.h"

typedef struct {
    PectinGpuBuffer commands, tiles;
    bool disabled;
} PectinClearState;

_Static_assert(sizeof(PectinClearState) == 56 && _Alignof(PectinClearState) == 8 &&
               offsetof(PectinClearState, commands) == 0 && offsetof(PectinClearState, tiles) == 24 &&
               offsetof(PectinClearState, disabled) == 48, "Fixed clear state");
_Static_assert(PECTIN_SUBMIT_CL == 5 && PECTIN_SUBMIT_BATCH == 11, "Fixed pass user client");
_Static_assert(sizeof(PectinRenderTarget) == 40 && _Alignof(PectinRenderTarget) == 8 &&
               offsetof(PectinRenderTarget, address) == 0 && offsetof(PectinRenderTarget, handle) == 4 &&
               offsetof(PectinRenderTarget, width) == 8 && offsetof(PectinRenderTarget, height) == 16 &&
               offsetof(PectinRenderTarget, pitch) == 24 && offsetof(PectinRenderTarget, clear) == 32 &&
               offsetof(PectinRenderTarget, load) == 36 && offsetof(PectinRenderTarget, depth) == 37,
               "Fixed render target");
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

bool pectin_begin_pass(PectinRenderer *, PectinRenderTarget);
void pectin_clip(PectinRenderer *, uint32_t, uint32_t, uint32_t, uint32_t);
int pectin_end_pass(PectinRenderer *, uint64_t *);
bool pectin_clear(PectinClearState *, mach_port_t, PectinRenderTarget, double *);

// The V3D 7.1 packers are generated static inlines. Retain the original
// initializer and function for each packet used in src/fixed_packets.rs.
_Static_assert(TILE_WIDTH_64_PIXELS == 3 && TILE_HEIGHT_64_PIXELS == 3 &&
               TILE_ALLOCATION_INITIAL_BLOCK_SIZE_128B == 1 && TILE_ALLOCATION_BLOCK_SIZE_128B == 1,
               "Fixed tile dimensions");
_Static_assert(V3D_OUTPUT_IMAGE_FORMAT_RGBA8 == 27 && V3D_MEMORY_FORMAT_RASTER == 0 &&
               RENDER_TARGET_0 == 0 && NONE == 8 && LIST_TRIANGLES == 2, "Fixed tile formats");
_Static_assert(V3D_INTERNAL_TYPE_DEPTH_32F == 0 && EARLY_Z_DIRECTION_LT_LE == 0 &&
               V3D_INTERNAL_BPP_32 == 0 && V3D_RENDER_TARGET_TYPE_CLAMP_8 == 8, "Fixed target");

#define PACKET(name, length, bytes) \
   _Static_assert(V3D71_##name##_length == length && sizeof(struct V3D71_##name) == bytes && \
                  _Alignof(struct V3D71_##name) == 4 && offsetof(struct V3D71_##name, opcode) == 0 && \
                  sizeof(((struct V3D71_##name *)0)->opcode) == 4, #name); \
   const struct V3D71_##name pectin_header_##name = { V3D71_##name##_header }; \
   void (*const pectin_pack_##name)(void *, uint8_t *, const struct V3D71_##name *) = V3D71_##name##_pack
#define MEMBER(name, field, byte, width) \
   _Static_assert(offsetof(struct V3D71_##name, field) == byte && \
                  sizeof(((struct V3D71_##name *)0)->field) == width, #name "." #field)

PACKET(CLIP_WINDOW, 9, 20);
MEMBER(CLIP_WINDOW, clip_window_height_in_pixels, 4, 4);
MEMBER(CLIP_WINDOW, clip_window_width_in_pixels, 8, 4);
MEMBER(CLIP_WINDOW, clip_window_bottom_pixel_coordinate, 12, 4);
MEMBER(CLIP_WINDOW, clip_window_left_pixel_coordinate, 16, 4);
PACKET(TILE_BINNING_MODE_CFG, 9, 28);
MEMBER(TILE_BINNING_MODE_CFG, height_in_pixels, 4, 4);
MEMBER(TILE_BINNING_MODE_CFG, width_in_pixels, 8, 4);
MEMBER(TILE_BINNING_MODE_CFG, log2_tile_height, 12, 4);
MEMBER(TILE_BINNING_MODE_CFG, log2_tile_width, 16, 4);
MEMBER(TILE_BINNING_MODE_CFG, tile_allocation_block_size, 20, 4);
MEMBER(TILE_BINNING_MODE_CFG, tile_allocation_initial_block_size, 24, 4);
PACKET(FLUSH_VCD_CACHE, 1, 4);
PACKET(OCCLUSION_QUERY_COUNTER, 5, 8);
MEMBER(OCCLUSION_QUERY_COUNTER, address, 4, 4);
PACKET(START_TILE_BINNING, 1, 4);
PACKET(VCM_CACHE_SIZE, 2, 12);
MEMBER(VCM_CACHE_SIZE, number_of_16_vertex_batches_for_rendering, 4, 4);
MEMBER(VCM_CACHE_SIZE, number_of_16_vertex_batches_for_binning, 8, 4);
PACKET(POINT_SIZE, 5, 8);
MEMBER(POINT_SIZE, point_size, 4, 4);
PACKET(LINE_WIDTH, 5, 8);
MEMBER(LINE_WIDTH, line_width, 4, 4);
PACKET(CLIPPER_XY_SCALING, 9, 12);
MEMBER(CLIPPER_XY_SCALING, viewport_half_height_in_1_64th_of_pixel, 4, 4);
MEMBER(CLIPPER_XY_SCALING, viewport_half_width_in_1_64th_of_pixel, 8, 4);
PACKET(CLIPPER_Z_SCALE_AND_OFFSET, 9, 12);
MEMBER(CLIPPER_Z_SCALE_AND_OFFSET, viewport_z_offset_zc_to_zs, 4, 4);
MEMBER(CLIPPER_Z_SCALE_AND_OFFSET, viewport_z_scale_zc_to_zs, 8, 4);
PACKET(CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, 9, 12);
MEMBER(CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, maximum_zw, 4, 4);
MEMBER(CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, minimum_zw, 8, 4);
PACKET(VIEWPORT_OFFSET, 9, 20);
MEMBER(VIEWPORT_OFFSET, coarse_y, 4, 4);
MEMBER(VIEWPORT_OFFSET, fine_y, 8, 4);
MEMBER(VIEWPORT_OFFSET, coarse_x, 12, 4);
MEMBER(VIEWPORT_OFFSET, fine_x, 16, 4);
PACKET(TILE_COORDINATES_IMPLICIT, 1, 4);
PACKET(LOAD_TILE_BUFFER_GENERAL, 13, 40);
MEMBER(LOAD_TILE_BUFFER_GENERAL, address, 4, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, height, 8, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, height_in_ub_or_stride, 12, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, r_b_swap, 16, 1);
MEMBER(LOAD_TILE_BUFFER_GENERAL, channel_reverse, 17, 1);
MEMBER(LOAD_TILE_BUFFER_GENERAL, force_alpha_1, 18, 1);
MEMBER(LOAD_TILE_BUFFER_GENERAL, input_image_format, 20, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, decimate_mode, 24, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, flip_y, 28, 1);
MEMBER(LOAD_TILE_BUFFER_GENERAL, memory_format, 32, 4);
MEMBER(LOAD_TILE_BUFFER_GENERAL, buffer_to_load, 36, 4);
PACKET(END_OF_LOADS, 1, 4);
PACKET(PRIM_LIST_FORMAT, 2, 12);
MEMBER(PRIM_LIST_FORMAT, tri_strip_or_fan, 4, 1);
MEMBER(PRIM_LIST_FORMAT, primitive_type, 8, 4);
PACKET(SET_INSTANCEID, 5, 8);
MEMBER(SET_INSTANCEID, instance_id, 4, 4);
PACKET(BRANCH_TO_IMPLICIT_TILE_LIST, 2, 8);
MEMBER(BRANCH_TO_IMPLICIT_TILE_LIST, tile_list_set_number, 4, 4);
PACKET(STORE_TILE_BUFFER_GENERAL, 13, 44);
MEMBER(STORE_TILE_BUFFER_GENERAL, address, 4, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, height, 8, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, height_in_ub_or_stride, 12, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, r_b_swap, 16, 1);
MEMBER(STORE_TILE_BUFFER_GENERAL, channel_reverse, 17, 1);
MEMBER(STORE_TILE_BUFFER_GENERAL, clear_buffer_being_stored, 18, 1);
MEMBER(STORE_TILE_BUFFER_GENERAL, output_image_format, 20, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, decimate_mode, 24, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, dither_mode, 28, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, flip_y, 32, 1);
MEMBER(STORE_TILE_BUFFER_GENERAL, memory_format, 36, 4);
MEMBER(STORE_TILE_BUFFER_GENERAL, buffer_to_store, 40, 4);
PACKET(CLEAR_RENDER_TARGETS, 1, 4);
PACKET(END_OF_TILE_MARKER, 1, 4);
PACKET(RETURN_FROM_SUB_LIST, 1, 4);
PACKET(TILE_RENDERING_MODE_CFG_COMMON, 9, 52);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, pad, 4, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, log2_tile_height, 8, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, log2_tile_width, 12, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, early_depth_stencil_clear, 16, 1);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, internal_depth_type, 20, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, early_z_disable, 24, 1);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, early_z_test_and_update_direction, 28, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, depth_buffer_disable, 32, 1);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, double_buffer_in_non_ms_mode, 33, 1);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, multisample_mode_4x, 34, 1);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, image_height_pixels, 36, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, image_width_pixels, 40, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, number_of_render_targets, 44, 4);
MEMBER(TILE_RENDERING_MODE_CFG_COMMON, sub_id, 48, 4);
PACKET(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, 9, 32);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, clear_color_low_bits, 4, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, internal_type_and_clamping, 8, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, internal_bpp, 12, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, stride, 16, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, base_address, 20, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, render_target_number, 24, 4);
MEMBER(TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, sub_id, 28, 4);
PACKET(TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, 9, 20);
MEMBER(TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, unused, 4, 4);
MEMBER(TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, z_clear_value, 8, 4);
MEMBER(TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, stencil_clear_value, 12, 4);
MEMBER(TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, sub_id, 16, 4);
PACKET(TILE_LIST_INITIAL_BLOCK_SIZE, 2, 12);
MEMBER(TILE_LIST_INITIAL_BLOCK_SIZE, use_auto_chained_tile_lists, 4, 1);
MEMBER(TILE_LIST_INITIAL_BLOCK_SIZE, size_of_first_block_in_chained_tile_lists, 8, 4);
PACKET(MULTICORE_RENDERING_TILE_LIST_SET_BASE, 5, 12);
MEMBER(MULTICORE_RENDERING_TILE_LIST_SET_BASE, address, 4, 4);
MEMBER(MULTICORE_RENDERING_TILE_LIST_SET_BASE, tile_list_set_number, 8, 4);
PACKET(TILE_COORDINATES, 4, 12);
MEMBER(TILE_COORDINATES, tile_row_number, 4, 4);
MEMBER(TILE_COORDINATES, tile_column_number, 8, 4);
PACKET(MULTICORE_RENDERING_SUPERTILE_CFG, 9, 36);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, number_of_bin_tile_lists, 4, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, supertile_raster_order, 8, 1);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, multicore_enable, 9, 1);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_height_in_tiles, 12, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_width_in_tiles, 16, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_height_in_supertiles, 20, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, total_frame_width_in_supertiles, 24, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, supertile_height_in_tiles, 28, 4);
MEMBER(MULTICORE_RENDERING_SUPERTILE_CFG, supertile_width_in_tiles, 32, 4);
PACKET(START_ADDRESS_OF_GENERIC_TILE_LIST, 9, 12);
MEMBER(START_ADDRESS_OF_GENERIC_TILE_LIST, start, 4, 4);
MEMBER(START_ADDRESS_OF_GENERIC_TILE_LIST, end, 8, 4);
PACKET(SUPERTILE_COORDINATES, 3, 12);
MEMBER(SUPERTILE_COORDINATES, row_number_in_supertiles, 4, 4);
MEMBER(SUPERTILE_COORDINATES, column_number_in_supertiles, 8, 4);
PACKET(END_OF_RENDERING, 1, 4);
PACKET(FLUSH, 1, 4);
#undef MEMBER
#undef PACKET
