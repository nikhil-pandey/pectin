/* Mesa identity probe, sizing helpers, packet packers and ABI checks.
 * Rust supplies resolved addresses and checks submission handles independently. */
#include "mfv3d.h"
#include "grid.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "job_packets.h"
#include <stddef.h>
#include <stdlib.h>
#include <time.h>
#include "common/v3d_device_info.c"
#include "tests/graphics/shader_formats.h"
#include "mesa_shader.h"

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#include "common/job_sizing.h"
#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(address) (*(address))
#define __gen_emit_reloc(data, address) ((void)0)
#define V3D_VERSION 71
#include "broadcom/cle/v3dx_pack.h"

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

_Static_assert(sizeof(PectinGrid) == 16 && _Alignof(PectinGrid) == 4, "supertile grid");
_Static_assert(offsetof(PectinGrid, width) == 0 && offsetof(PectinGrid, height) == 4 &&
               offsetof(PectinGrid, columns) == 8 && offsetof(PectinGrid, rows) == 12, "grid fields");

LAYOUT(mf_rect, 16, 4);
LAYOUT(mf_cl, 40, 8);
FIELD(mf_cl, size, 32);
LAYOUT(mf_job_pool, 56, 8);
FIELD(mf_job_pool, tiles, 40);
LAYOUT(mf_zs_target, 48, 8);
FIELD(mf_zs_target, load, 44);
LAYOUT(mf_rt_target, 128, 8);
FIELD(mf_rt_target, clear, 48);
FIELD(mf_rt_target, resolve, 80);
FIELD(mf_rt_target, layer_stride, 120);
LAYOUT(mf_job, 2160, 8);
FIELD(mf_job, bcl, 24);
FIELD(mf_job, indirect, 104);
FIELD(mf_job, bcl_bo, 144);
FIELD(mf_job, bos, 184);
FIELD(mf_job, bo_count, 696);
FIELD(mf_job, color, 704);
FIELD(mf_job, copy, 792);
FIELD(mf_job, zs, 840);
FIELD(mf_job, has_zs, 936);
FIELD(mf_job, load, 952);
FIELD(mf_job, width, 972);
FIELD(mf_job, failed, 1000);
FIELD(mf_job, perf_sync_bytes, 1008);
FIELD(mf_job, bb_x0, 1032);
FIELD(mf_job, cover_touch, 1056);
FIELD(mf_job, general, 1120);
FIELD(mf_job, rt, 1128);
FIELD(mf_job, counting, 2152);
FIELD(mf_job, layers, 2156);

LAYOUT(mf_block, 2, 1);
LAYOUT(mf_surface, 40, 8);
FIELD(mf_surface, offset, 8);
FIELD(mf_surface, tiling, 28);
FIELD(mf_surface, levels, 36);
LAYOUT(mf_miptree, 368, 4);
FIELD(mf_miptree, slice, 8);
FIELD(mf_miptree, slice[0].tiling, 28);
FIELD(mf_miptree, slice[1], 32);
LAYOUT(mf_submit_tfu, 72, 4);

_Static_assert(MF_MAX_LEVELS == 15 && MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_RGBA8_UNORM == 1 &&
               MF_FORMAT_R32_UINT == 2 && MF_FORMAT_RGBA16F == 3 && MF_FORMAT_ASTC_12X12_SRGB == 96,
               "mip format range");
_Static_assert(MF_TILING_RASTER == 0 && MF_TILING_UIF_NO_XOR == 1 && MF_TILING_UIF_XOR == 2 &&
               MF_TILING_LINEARTILE == 3 && MF_TILING_UBLINEAR_1 == 4 && MF_TILING_UBLINEAR_2 == 5,
               "transfer tiling");
_Static_assert(TEXTURE_DATA_FORMAT_R8 == 0 && TEXTURE_DATA_FORMAT_R16F == 16 &&
               TEXTURE_DATA_FORMAT_RGBA8 == 4 && TEXTURE_DATA_FORMAT_RGBA16F == 18 &&
               TEXTURE_DATA_FORMAT_RGBA32F == 31, "TFU output texture type");
_Static_assert(V3D71_TFU_ICFG_FORMAT_RASTER == 0 && V3D71_TFU_ICFG_OTYPE_SHIFT == 16 &&
               V3D71_TFU_IOC_FORMAT_SHIFT == 12 && V3D71_TFU_IOC_STRIDE_SHIFT == 16 &&
               V3D71_TFU_IOC_FORMAT_LINEARTILE == 3 && V3D71_TFU_IOC_FORMAT_UBLINEAR_1_COLUMN == 4 &&
               V3D71_TFU_IOC_FORMAT_UBLINEAR_2_COLUMN == 5 && V3D71_TFU_IOC_FORMAT_UIF_NO_XOR == 6 &&
               V3D71_TFU_IOC_FORMAT_UIF_XOR == 7, "TFU register fields");

uint32_t pectin_mesa_utile_width(int cpp) { return v3d_utile_width(cpp); }
uint32_t pectin_mesa_utile_height(int cpp) { return v3d_utile_height(cpp); }

uint32_t pectin_mesa_log2_tile_size(uint32_t pixels) { return log2_tile_size(pixels); }
uint32_t pectin_mesa_rt_stride(uint32_t width, uint32_t bpp)
{
   return v3d_compute_rt_row_row_stride_128_bits(width, v3d_internal_bpp_words(bpp));
}

_Static_assert(MF_MAX_LAYERS == 256 && MF_MAX_RTS == 8 && MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2,
               "render limits and load actions");
_Static_assert(NONE == 8 && Z == 9 && STENCIL == 10 && ZSTENCIL == 11 && LIST_TRIANGLES == 2 &&
               TILE_ALLOCATION_BLOCK_SIZE_64B == 0, "tile lists");
_Static_assert(V3D_DECIMATE_MODE_SAMPLE_0 == 0 && V3D_DECIMATE_MODE_4X == 1 &&
               V3D_DECIMATE_MODE_ALL_SAMPLES == 3 && V3D_MEMORY_FORMAT_RASTER == 0 &&
               V3D_MEMORY_FORMAT_UIF_NO_XOR == 4 && V3D_MEMORY_FORMAT_UIF_XOR == 5,
               "tile transfers");

LAYOUT(mf_compute_dispatch, 2128, 8);
FIELD(mf_compute_dispatch, wg_x, 8);
FIELD(mf_compute_dispatch, base_x, 20);
FIELD(mf_compute_dispatch, ubo_bo, 32);
FIELD(mf_compute_dispatch, ssbo_bo, 544);
FIELD(mf_compute_dispatch, ssbo_readonly_mask, 1568);
FIELD(mf_compute_dispatch, textures, 1576);
FIELD(mf_compute_dispatch, num_textures, 2088);
FIELD(mf_compute_dispatch, all_x, 2092);
FIELD(mf_compute_dispatch, not_first, 2104);
FIELD(mf_compute_dispatch, used, 2112);
FIELD(mf_compute_dispatch, used_count, 2120);
FIELD(mf_compute_dispatch, used_written, 2124);
LAYOUT(mf_texture_binding, 32, 8);
FIELD(mf_texture_binding, linear_filter, 8);
FIELD(mf_texture_binding, swizzle, 17);
FIELD(mf_texture_binding, min_lod, 22);
FIELD(mf_texture_binding, max_aniso, 26);

_Static_assert(sizeof(struct mf_draw) == 1360 && _Alignof(struct mf_draw) == 8, "draw");
_Static_assert(sizeof(struct mf_vertex_buffer) == 16, "vertex binding");
_Static_assert(sizeof(struct mf_draw_rt) == 8, "blend state");
_Static_assert(sizeof(struct mf_stencil_face) == 7, "stencil face");
FIELD(mf_draw, vb, 8);
FIELD(mf_draw, first_vertex, 88);
FIELD(mf_draw, ubo_bo, 96);
FIELD(mf_draw, ubo_offset, 160);
FIELD(mf_draw, textures, 192);
FIELD(mf_draw, num_textures, 960);
FIELD(mf_draw, vp_x, 964);
FIELD(mf_draw, sc_x0, 984);
FIELD(mf_draw, blend_custom, 1000);
FIELD(mf_draw, depth_enable, 1008);
FIELD(mf_draw, depth_bias_factor, 1016);
FIELD(mf_draw, vp_zmin, 1040);
FIELD(mf_draw, stencil_front, 1050);
FIELD(mf_draw, prim_type, 1066);
FIELD(mf_draw, sample_coverage, 1084);
FIELD(mf_draw, index_bo, 1088);
FIELD(mf_draw, base_vertex, 1108);
FIELD(mf_draw, extra_vbs, 1120);
FIELD(mf_draw, attr_vb, 1184);
FIELD(mf_draw, attr_divisor, 1216);
FIELD(mf_draw, rt, 1280);
FIELD(mf_draw, ubos, 1288);
FIELD(mf_draw, ubo_count, 1304);
FIELD(mf_draw, blend_color, 1312);
FIELD(mf_draw, used, 1328);
FIELD(mf_draw, counter_bo, 1344);
FIELD(v3d_device_info, clipper_xy_granularity, 16);
LAYOUT(v3d_vs_prog_data, 344, 8);
FIELD(v3d_vs_prog_data, uses_iid, 56);
FIELD(v3d_vs_prog_data, uses_biid, 57);
FIELD(v3d_vs_prog_data, uses_vid, 58);
FIELD(v3d_vs_prog_data, vattr_sizes, 59);
FIELD(v3d_vs_prog_data, vpm_input_size, 76);
FIELD(v3d_vs_prog_data, vpm_output_size, 80);
FIELD(v3d_vs_prog_data, writes_psiz, 86);
LAYOUT(v3d_fs_prog_data, 168, 8);
FIELD(v3d_fs_prog_data, uses_pid, 56);
FIELD(v3d_fs_prog_data, flat_shade_flags, 124);
FIELD(v3d_fs_prog_data, noperspective_flags, 136);
FIELD(v3d_fs_prog_data, centroid_flags, 148);
FIELD(v3d_fs_prog_data, num_inputs, 160);
FIELD(v3d_fs_prog_data, writes_z, 161);
FIELD(v3d_fs_prog_data, disable_ez, 163);
FIELD(v3d_fs_prog_data, uses_center_w, 164);
FIELD(v3d_fs_prog_data, uses_implicit_point_line_varyings, 165);
FIELD(v3d_fs_prog_data, lock_scoreboard_on_first_thrsw, 166);
LAYOUT(v3d_gs_prog_data, 152, 8);
FIELD(v3d_gs_prog_data, uses_pid, 56);
FIELD(v3d_gs_prog_data, num_invocations, 146);
FIELD(v3d_gs_prog_data, writes_psiz, 147);

FIELD(mf_perf_counters, sync_bytes, 296);
FIELD(mf_perf_counters, sync_skipped_bytes, 304);
_Static_assert(MF_MAX_JOB_BOS == 64 && MF_CS_MAX_TEXTURES == 16 && QUNIFORM_UNIFORM == 1, "dispatch bounds");
_Static_assert(V3D_CSD_CFG012_WG_COUNT_SHIFT == 16 && V3D_CSD_CFG3_MAX_SG_ID_SHIFT == 20 &&
               V3D_CSD_CFG3_BATCHES_PER_SG_M1_SHIFT == 12 && V3D_CSD_CFG3_WGS_PER_SG_SHIFT == 8 &&
               V3D_CSD_CFG3_WG_SIZE_SHIFT == 0 && V3D_CSD_CFG5_SINGLE_SEG == 2 && V3D_CSD_CFG5_THREADING == 1,
               "CSD configuration");

_Static_assert(sizeof(struct v3d_fs_key) == 296 && _Alignof(struct v3d_fs_key) == 4, "FS key");
_Static_assert(sizeof(struct mf_fs_ms) == 55, "sample state");
_Static_assert(sizeof(struct mf_shader) == 32 && sizeof(struct mf_render_pipeline) == 256, "render ABI");
_Static_assert(sizeof(struct mf_compute_pipeline) == 64 && sizeof(struct mf_fs_inputs) == 72, "compute and input ABI");

/* The independent fragment key comparison writes these offsets directly. */
#define KEY_FIELD(field, offset) _Static_assert(offsetof(struct v3d_fs_key, field) == (offset), #field)
KEY_FIELD(base.sampler_is_32b, 0);
KEY_FIELD(base.is_last_geometry_stage, 4);
KEY_FIELD(is_points, 12);
KEY_FIELD(msaa, 16);
KEY_FIELD(sample_alpha_to_coverage, 17);
KEY_FIELD(sample_alpha_to_one, 18);
KEY_FIELD(software_blend, 20);
KEY_FIELD(cbufs, 22);
KEY_FIELD(swap_color_rb, 23);
KEY_FIELD(f32_color_rb, 24);
KEY_FIELD(norm_16, 25);
KEY_FIELD(snorm, 26);
KEY_FIELD(ucp_enables, 27);
KEY_FIELD(color_fmt[0].format, 28);
KEY_FIELD(color_fmt[0].swizzle, 32);
KEY_FIELD(blend[0].rgb_func, 92);
KEY_FIELD(blend[0].rgb_src_factor, 96);
KEY_FIELD(blend[0].rgb_dst_factor, 100);
KEY_FIELD(blend[0].alpha_func, 104);
KEY_FIELD(blend[0].alpha_src_factor, 108);
KEY_FIELD(blend[0].alpha_dst_factor, 112);
KEY_FIELD(logicop_func, 284);
#undef KEY_FIELD

_Static_assert(MF_FORMAT_ASTC_12X12_SRGB == 96 && MF_FORMAT_RGB10A2_UINT == 42 && MF_FORMAT_RGB9E5 == 58,
               "fragment format range");
/* The render fixture compares Metal and V3D draw records in Rust. Check
 * its numeric mappings against the native headers used for this key. */
_Static_assert(PIPE_BLENDFACTOR_ZERO == 17 && PIPE_BLENDFACTOR_ONE == 1 && PIPE_BLENDFACTOR_SRC_COLOR == 2 &&
               PIPE_BLENDFACTOR_INV_SRC_COLOR == 18 && PIPE_BLENDFACTOR_SRC_ALPHA == 3 &&
               PIPE_BLENDFACTOR_INV_SRC_ALPHA == 19 && PIPE_BLENDFACTOR_DST_COLOR == 5 &&
               PIPE_BLENDFACTOR_INV_DST_COLOR == 21 && PIPE_BLENDFACTOR_DST_ALPHA == 4 &&
               PIPE_BLENDFACTOR_INV_DST_ALPHA == 20 && PIPE_BLENDFACTOR_SRC_ALPHA_SATURATE == 6 &&
               PIPE_BLENDFACTOR_CONST_COLOR == 7 && PIPE_BLENDFACTOR_INV_CONST_COLOR == 23 &&
               PIPE_BLENDFACTOR_CONST_ALPHA == 8 && PIPE_BLENDFACTOR_INV_CONST_ALPHA == 24 &&
               PIPE_BLENDFACTOR_SRC1_COLOR == 9 && PIPE_BLENDFACTOR_INV_SRC1_COLOR == 25 &&
               PIPE_BLENDFACTOR_SRC1_ALPHA == 10 && PIPE_BLENDFACTOR_INV_SRC1_ALPHA == 26,
               "pipe blend factors");
_Static_assert(PIPE_BLEND_ADD == 0 && PIPE_BLEND_SUBTRACT == 1 && PIPE_BLEND_REVERSE_SUBTRACT == 2 &&
               PIPE_BLEND_MIN == 3 && PIPE_BLEND_MAX == 4, "pipe blend operations");
_Static_assert(MF_ATTR_FLOAT == 0 && MF_ATTR_HALF == 1 && MF_ATTR_UBYTE_NORM == 2 && MF_ATTR_BYTE_NORM == 3 &&
               MF_ATTR_USHORT_NORM == 4 && MF_ATTR_SHORT_NORM == 5 && MF_ATTR_UINT == 6 && MF_ATTR_INT == 7 &&
               MF_ATTR_USHORT == 8 && MF_ATTR_UBYTE == 9 && MF_ATTR_UBYTE_SCALED == 10 && MF_ATTR_BYTE == 11 &&
               MF_ATTR_BYTE_SCALED == 12 && MF_ATTR_USHORT_SCALED == 13 && MF_ATTR_SHORT == 14 &&
               MF_ATTR_SHORT_SCALED == 15 && MF_ATTR_UINT_SCALED == 16 && MF_ATTR_INT_SCALED == 17 &&
               MF_ATTR_UINT2101010_NORM == 18 && MF_ATTR_INT2101010_NORM == 19, "vertex attributes");
_Static_assert(MF_PRIM_TRIANGLES == 0 && MF_PRIM_TRIANGLE_STRIP == 1 && MF_PRIM_LINES == 3 &&
               MF_PRIM_LINE_STRIP == 4 && MF_PRIM_POINTS == 5, "draw primitives");
_Static_assert(MF_GS_PRIM_POINTS == 0 && MF_GS_PRIM_LINES == 1 && MF_GS_PRIM_TRIANGLES == 2 &&
               MF_GS_PRIM_TRIANGLE_STRIP == 3, "geometry primitives");
_Static_assert(MF_STENCIL_KEEP == 1 && MF_STENCIL_ZERO == 0 && MF_CULL_FRONT == 1 && MF_CULL_BACK == 2 &&
               MF_CULL_NONE == 0 && MF_INDEX_U32 == 1 && MF_INDEX_U16 == 0, "raster state");

_Static_assert(sizeof(struct mf_draw) == 1360 && _Alignof(struct mf_draw) == 8, "render draw");
#define DRAW_FIELD(field, offset) _Static_assert(offsetof(struct mf_draw, field) == (offset), #field)
DRAW_FIELD(vp_x, 964);
DRAW_FIELD(vp_y, 968);
DRAW_FIELD(vp_w, 972);
DRAW_FIELD(vp_h, 976);
DRAW_FIELD(has_scissor, 980);
DRAW_FIELD(sc_x0, 984);
DRAW_FIELD(sc_y0, 988);
DRAW_FIELD(sc_x1, 992);
DRAW_FIELD(sc_y1, 996);
DRAW_FIELD(depth_enable, 1008);
DRAW_FIELD(depth_write, 1009);
DRAW_FIELD(depth_func, 1010);
DRAW_FIELD(depth_clamp, 1011);
DRAW_FIELD(depth_bias_enable, 1012);
DRAW_FIELD(depth_bias_factor, 1016);
DRAW_FIELD(depth_bias_units, 1020);
DRAW_FIELD(depth_bias_limit, 1024);
DRAW_FIELD(depth_bounds_enable, 1028);
DRAW_FIELD(depth_bounds_min, 1032);
DRAW_FIELD(depth_bounds_max, 1036);
DRAW_FIELD(vp_zmin, 1040);
DRAW_FIELD(vp_zmax, 1044);
DRAW_FIELD(stencil_enable, 1048);
DRAW_FIELD(stencil_two_sided, 1049);
DRAW_FIELD(stencil_front, 1050);
DRAW_FIELD(stencil_back, 1057);
DRAW_FIELD(cull_mode, 1064);
DRAW_FIELD(front_ccw, 1065);
DRAW_FIELD(wireframe, 1076);
DRAW_FIELD(wirepoints, 1077);
DRAW_FIELD(index_type, 1104);
DRAW_FIELD(provoking_first, 1106);
#undef DRAW_FIELD

_Static_assert(PIPE_LOGICOP_CLEAR == 0 && PIPE_LOGICOP_NOR == 1 && PIPE_LOGICOP_AND_INVERTED == 2 &&
               PIPE_LOGICOP_COPY_INVERTED == 3 && PIPE_LOGICOP_AND_REVERSE == 4 && PIPE_LOGICOP_INVERT == 5 &&
               PIPE_LOGICOP_XOR == 6 && PIPE_LOGICOP_NAND == 7 && PIPE_LOGICOP_AND == 8 && PIPE_LOGICOP_EQUIV == 9 &&
               PIPE_LOGICOP_NOOP == 10 && PIPE_LOGICOP_OR_INVERTED == 11 && PIPE_LOGICOP_COPY == 12 &&
               PIPE_LOGICOP_OR_REVERSE == 13 && PIPE_LOGICOP_OR == 14 && PIPE_LOGICOP_SET == 15,
               "pipe logic operations");

_Static_assert(ENOTTY == 25, "unsupported device request");
#ifdef __APPLE__
_Static_assert(CLOCK_UPTIME_RAW == 8, "Darwin uptime clock");
#else
_Static_assert(CLOCK_MONOTONIC == 1 && sizeof(struct timespec) == 16, "Linux monotonic clock");
#endif

#define PACK(name, bytes) \
   _Static_assert(V3D71_##name##_length == bytes, #name); \
   void pectin_mesa_##name(uint8_t *out, const struct V3D71_##name *fields) \
   { V3D71_##name##_pack(NULL, out, fields); }
#include "crates/graphics-v3d/mesa_packets.h"
