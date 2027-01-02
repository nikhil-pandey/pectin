/* Check the Mesa compiler records read directly by the Rust draw and
 * dispatch encoders, shader compiler and reporter. */
#include "mfv3d.h"
#include <stddef.h>
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "util/format_rgb9e5.h"

uint32_t
pectin_v3d_rgb9e5(float red, float green, float blue)
{
   return float3_to_rgb9e5((const float[3]){ red, green, blue });
}

/* Shared program records used directly by Rust. The shader adapter also
 * checks the uniform list where shader caching is built. */
#define CHECK_FIELD(record, field, offset, bytes) \
   _Static_assert(offsetof(struct record, field) == offset && \
                  sizeof(((struct record *)0)->field) == bytes, #record "." #field)
_Static_assert(sizeof(struct v3d_uniform_list) == 24, "uniform list");
CHECK_FIELD(v3d_uniform_list, contents, 0, 8);
CHECK_FIELD(v3d_uniform_list, data, 8, 8);
CHECK_FIELD(v3d_uniform_list, count, 16, 4);
_Static_assert(sizeof(struct v3d_prog_data) == 56 && _Alignof(struct v3d_prog_data) == 8, "stage data");
CHECK_FIELD(v3d_prog_data, uniforms, 0, 24);
CHECK_FIELD(v3d_prog_data, spill_size, 24, 4);
CHECK_FIELD(v3d_prog_data, tmu_spills, 28, 4);
CHECK_FIELD(v3d_prog_data, tmu_fills, 32, 4);
CHECK_FIELD(v3d_prog_data, compile_strategy_idx, 44, 1);
CHECK_FIELD(v3d_prog_data, threads, 45, 1);
CHECK_FIELD(v3d_prog_data, single_seg, 46, 1);
CHECK_FIELD(v3d_prog_data, has_control_barrier, 48, 1);
_Static_assert(sizeof(struct v3d_compute_prog_data) == 72 &&
               _Alignof(struct v3d_compute_prog_data) == 8, "compute data");
CHECK_FIELD(v3d_compute_prog_data, base, 0, 56);
CHECK_FIELD(v3d_compute_prog_data, shared_size, 56, 4);
CHECK_FIELD(v3d_compute_prog_data, local_size, 60, 6);
CHECK_FIELD(v3d_compute_prog_data, can_use_supergroups, 66, 1);
_Static_assert(sizeof(struct v3d_vs_prog_data) == 344 &&
               _Alignof(struct v3d_vs_prog_data) == 8, "vertex data");
CHECK_FIELD(v3d_vs_prog_data, base, 0, 56);
CHECK_FIELD(v3d_vs_prog_data, uses_iid, 56, 1);
CHECK_FIELD(v3d_vs_prog_data, uses_biid, 57, 1);
CHECK_FIELD(v3d_vs_prog_data, uses_vid, 58, 1);
CHECK_FIELD(v3d_vs_prog_data, vattr_sizes, 59, 16);
CHECK_FIELD(v3d_vs_prog_data, vpm_input_size, 76, 4);
CHECK_FIELD(v3d_vs_prog_data, vpm_output_size, 80, 4);
CHECK_FIELD(v3d_vs_prog_data, writes_psiz, 86, 1);
_Static_assert(sizeof(struct v3d_gs_prog_data) == 152 &&
               _Alignof(struct v3d_gs_prog_data) == 8, "geometry data");
CHECK_FIELD(v3d_gs_prog_data, base, 0, 56);
CHECK_FIELD(v3d_gs_prog_data, uses_pid, 56, 1);
CHECK_FIELD(v3d_gs_prog_data, num_inputs, 73, 1);
CHECK_FIELD(v3d_gs_prog_data, input_slots, 74, 64);
CHECK_FIELD(v3d_gs_prog_data, num_invocations, 146, 1);
CHECK_FIELD(v3d_gs_prog_data, writes_psiz, 147, 1);
_Static_assert(sizeof(struct v3d_fs_prog_data) == 168 &&
               _Alignof(struct v3d_fs_prog_data) == 8, "fragment data");
CHECK_FIELD(v3d_fs_prog_data, base, 0, 56);
CHECK_FIELD(v3d_fs_prog_data, uses_pid, 56, 1);
CHECK_FIELD(v3d_fs_prog_data, input_slots, 57, 64);
CHECK_FIELD(v3d_fs_prog_data, flat_shade_flags, 124, 12);
CHECK_FIELD(v3d_fs_prog_data, noperspective_flags, 136, 12);
CHECK_FIELD(v3d_fs_prog_data, centroid_flags, 148, 12);
CHECK_FIELD(v3d_fs_prog_data, num_inputs, 160, 1);
CHECK_FIELD(v3d_fs_prog_data, writes_z, 161, 1);
CHECK_FIELD(v3d_fs_prog_data, writes_z_from_fep, 162, 1);
CHECK_FIELD(v3d_fs_prog_data, disable_ez, 163, 1);
CHECK_FIELD(v3d_fs_prog_data, uses_center_w, 164, 1);
CHECK_FIELD(v3d_fs_prog_data, uses_implicit_point_line_varyings, 165, 1);
CHECK_FIELD(v3d_fs_prog_data, lock_scoreboard_on_first_thrsw, 166, 1);
CHECK_FIELD(v3d_fs_prog_data, force_per_sample_msaa, 167, 1);
#undef CHECK_FIELD

_Static_assert(sizeof(enum quniform_contents) == 4, "uniform kind width");
#define CHECK_UNIFORM(name, value) _Static_assert(QUNIFORM_##name == value, #name)
CHECK_UNIFORM(CONSTANT, 0);
CHECK_UNIFORM(TMU_CONFIG_P0, 6);
CHECK_UNIFORM(TMU_CONFIG_P1, 7);
CHECK_UNIFORM(TEXTURE_FIRST_LEVEL, 9);
CHECK_UNIFORM(TEXTURE_WIDTH, 10);
CHECK_UNIFORM(TEXTURE_HEIGHT, 11);
CHECK_UNIFORM(TEXTURE_DEPTH, 12);
CHECK_UNIFORM(TEXTURE_ARRAY_SIZE, 13);
CHECK_UNIFORM(TEXTURE_LEVELS, 14);
CHECK_UNIFORM(TEXTURE_SAMPLES, 15);
CHECK_UNIFORM(UBO_ADDR, 16);
CHECK_UNIFORM(SSBO_OFFSET, 19);
CHECK_UNIFORM(GET_SSBO_SIZE, 20);
CHECK_UNIFORM(GET_UBO_SIZE, 21);
CHECK_UNIFORM(NUM_WORK_GROUPS, 28);
CHECK_UNIFORM(WORK_GROUP_BASE, 29);
CHECK_UNIFORM(SPILL_OFFSET, 31);
CHECK_UNIFORM(SPILL_SIZE_PER_THREAD, 32);
CHECK_UNIFORM(SHARED_OFFSET, 33);
CHECK_UNIFORM(VIEWPORT_X_SCALE, 2);
CHECK_UNIFORM(VIEWPORT_Y_SCALE, 3);
CHECK_UNIFORM(VIEWPORT_Z_OFFSET, 4);
CHECK_UNIFORM(VIEWPORT_Z_SCALE, 5);
CHECK_UNIFORM(LINE_WIDTH, 26);
CHECK_UNIFORM(AA_LINE_WIDTH, 27);
CHECK_UNIFORM(FB_LAYERS, 35);
CHECK_UNIFORM(BLEND_CONSTANT_R, 42);
CHECK_UNIFORM(BLEND_CONSTANT_G, 43);
CHECK_UNIFORM(BLEND_CONSTANT_B, 44);
CHECK_UNIFORM(BLEND_CONSTANT_A, 45);
#undef CHECK_UNIFORM
