/* Mesa owns the program layout. Copy just the fields used by the Rust
 * dispatch encoder, borrowing the two uniform arrays for this call. */
#include "mfv3d.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "util/format_rgb9e5.h"

/* Keep the contraction policy of graphics/flags.sh. Clang fuses this on
 * arm64 and rounds twice on x86_64, changing codes at half-step boundaries. */
double
pectin_v3d_xr_scale(double value)
{
   return value * 510.0 + 384.0;
}

uint32_t
pectin_v3d_rgb9e5(float red, float green, float blue)
{
   return float3_to_rgb9e5((const float[3]){ red, green, blue });
}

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
#undef CHECK_UNIFORM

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

FILE *
pectin_v3d_stderr(void)
{
   return stderr;
}
