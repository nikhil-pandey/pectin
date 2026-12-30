/* Mesa owns the program layouts. Copy the fields used by the Rust draw
 * and dispatch encoders, borrowing their uniform arrays for one call. */
#include "mfv3d.h"
#include <stddef.h>
#include <string.h>
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "util/format_rgb9e5.h"

#if 0 /* job_ffi/finish.rs now follows the same rounding policy. */
/* Keep the contraction policy of graphics/flags.sh. Clang fuses this on
 * arm64 and rounds twice on x86_64, changing codes at half-step boundaries. */
double
pectin_v3d_xr_scale(double value)
{
   return value * 510.0 + 384.0;
}
#endif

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
CHECK_FIELD(v3d_prog_data, threads, 45, 1);
CHECK_FIELD(v3d_prog_data, single_seg, 46, 1);
CHECK_FIELD(v3d_prog_data, has_control_barrier, 48, 1);
_Static_assert(sizeof(struct v3d_compute_prog_data) == 72 &&
               _Alignof(struct v3d_compute_prog_data) == 8, "compute data");
CHECK_FIELD(v3d_compute_prog_data, base, 0, 56);
CHECK_FIELD(v3d_compute_prog_data, shared_size, 56, 4);
CHECK_FIELD(v3d_compute_prog_data, local_size, 60, 6);
CHECK_FIELD(v3d_compute_prog_data, can_use_supergroups, 66, 1);
#undef CHECK_FIELD

#if 0 /* Rust reads the common and compute records directly. */
struct pectin_compute_info {
   const enum quniform_contents *kinds;
   const uint32_t *data;
   uint32_t count;
   uint32_t shared_size;
   uint16_t local_size[3];
   uint8_t threads;
   bool single_seg;
   bool has_control_barrier;
   bool can_use_supergroups;
   bool exact_batches;
};

_Static_assert(sizeof(struct pectin_compute_info) == 40, "compute metadata");
#endif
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

#if 0 /* Retained batch count and metadata projection. */
struct pectin_compute_info
pectin_v3d_compute_info(const struct v3d_device_info *info, const struct v3d_compute_prog_data *prog)
{
   return (struct pectin_compute_info){
      .kinds = prog->base.uniforms.contents,
      .data = prog->base.uniforms.data,
      .count = prog->base.uniforms.count,
      .shared_size = prog->shared_size,
      .local_size = { prog->local_size[0], prog->local_size[1], prog->local_size[2] },
      .threads = prog->base.threads,
      .single_seg = prog->base.single_seg,
      .has_control_barrier = prog->base.has_control_barrier,
      .can_use_supergroups = prog->can_use_supergroups,
      /* 7.1.6 introduced the exact batch count. */
      .exact_batches = info->ver > 71 || (info->ver == 71 && info->rev >= 6),
   };
}

#endif

#if 0 /* Rust binds the standard stream directly. */
FILE *
pectin_v3d_stderr(void)
{
   return stderr;
}
#endif

/* Draws read separate compiler records for each stage. Keep their layouts
 * and the device's clipper granularity on this side of the interface. */
struct pectin_vertex_info {
   uint32_t vpm_input_size, vpm_output_size;
   uint8_t vattr_sizes[16];
   bool uses_vid, uses_iid, uses_biid, writes_psiz;
};

struct pectin_fragment_info {
   uint32_t flat[3], noperspective[3], centroid[3];
   uint8_t num_inputs;
   bool writes_z, disable_ez, uses_center_w, uses_pid, wait_first, implicit_varyings;
};

struct pectin_geometry_info {
   bool uses_pid, writes_psiz;
   uint8_t num_invocations;
};

struct pectin_draw_info {
   float granularity;
   struct pectin_vertex_info cs, vs;
   struct pectin_fragment_info fs;
   struct pectin_geometry_info gs_bin, gs;
};

_Static_assert(sizeof(struct pectin_vertex_info) == 28, "vertex metadata");
_Static_assert(sizeof(struct pectin_fragment_info) == 44, "fragment metadata");
_Static_assert(sizeof(struct pectin_geometry_info) == 3, "geometry metadata");
_Static_assert(sizeof(struct pectin_draw_info) == 112, "draw metadata");
_Static_assert(offsetof(struct pectin_draw_info, fs) == 60, "fragment metadata");
_Static_assert(offsetof(struct pectin_draw_info, gs_bin) == 104, "geometry metadata");

#if 0 /* Rust reads the same stage prefix for render and compute. */
struct pectin_draw_program {
   const enum quniform_contents *kinds;
   const uint32_t *data;
   uint32_t count;
   uint8_t threads;
   bool single_seg;
};

_Static_assert(sizeof(struct pectin_draw_program) == 24, "draw program");
_Static_assert(offsetof(struct pectin_draw_program, count) == 16, "draw uniform count");
_Static_assert(offsetof(struct pectin_draw_program, threads) == 20, "draw threads");

struct pectin_draw_program
pectin_v3d_draw_program(const struct v3d_prog_data *prog)
{
   return (struct pectin_draw_program){
      .kinds = prog->uniforms.contents, .data = prog->uniforms.data, .count = prog->uniforms.count,
      .threads = prog->threads, .single_seg = prog->single_seg,
   };
}

#endif

static struct pectin_vertex_info
vertex_info(const struct v3d_vs_prog_data *prog)
{
   struct pectin_vertex_info info = {
      .vpm_input_size = prog->vpm_input_size, .vpm_output_size = prog->vpm_output_size,
      .uses_vid = prog->uses_vid, .uses_iid = prog->uses_iid, .uses_biid = prog->uses_biid,
      .writes_psiz = prog->writes_psiz,
   };
   _Static_assert(sizeof(info.vattr_sizes) == sizeof(prog->vattr_sizes), "vertex inputs");
   memcpy(info.vattr_sizes, prog->vattr_sizes, sizeof(info.vattr_sizes));
   return info;
}

static struct pectin_geometry_info
geometry_info(const struct v3d_gs_prog_data *prog)
{
   return (struct pectin_geometry_info){ prog->uses_pid, prog->writes_psiz, prog->num_invocations };
}

struct pectin_draw_info
pectin_v3d_draw_info(const struct v3d_device_info *dev, const struct mf_render_pipeline *p)
{
   const struct v3d_fs_prog_data *fs = (const void *)p->fs.prog_data;
   struct pectin_draw_info info = {
      .granularity = dev->clipper_xy_granularity,
      .cs = vertex_info((const void *)p->cs.prog_data),
      .vs = vertex_info((const void *)p->vs.prog_data),
      .fs = {
         .num_inputs = fs->num_inputs, .writes_z = fs->writes_z, .disable_ez = fs->disable_ez,
         .uses_center_w = fs->uses_center_w, .uses_pid = fs->uses_pid,
         .wait_first = fs->lock_scoreboard_on_first_thrsw,
         .implicit_varyings = fs->uses_implicit_point_line_varyings,
      },
   };
   _Static_assert(sizeof(info.fs.flat) == sizeof(fs->flat_shade_flags), "flat flags");
   _Static_assert(sizeof(info.fs.noperspective) == sizeof(fs->noperspective_flags), "noperspective flags");
   _Static_assert(sizeof(info.fs.centroid) == sizeof(fs->centroid_flags), "centroid flags");
   memcpy(info.fs.flat, fs->flat_shade_flags, sizeof(info.fs.flat));
   memcpy(info.fs.noperspective, fs->noperspective_flags, sizeof(info.fs.noperspective));
   memcpy(info.fs.centroid, fs->centroid_flags, sizeof(info.fs.centroid));
   if (p->has_gs) {
      info.gs_bin = geometry_info((const void *)p->gs_bin.prog_data);
      info.gs = geometry_info((const void *)p->gs.prog_data);
   }
   return info;
}
