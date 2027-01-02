/* Mesa inline helpers, generated packers and compile-time ABI checks.
 * Rust supplies resolved addresses and checks submission handles independently. */
#include "mfv3d.h"
#include "grid.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "job_packets.h"
#include <stddef.h>
#include <stdlib.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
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

#define PACK(name, bytes) \
   _Static_assert(V3D71_##name##_length == bytes, #name); \
   void pectin_mesa_##name(uint8_t *out, const struct V3D71_##name *fields) \
   { V3D71_##name##_pack(NULL, out, fields); }
#include "crates/graphics-v3d/mesa_packets.h"
