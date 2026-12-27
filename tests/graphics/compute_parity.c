/* Exercise the C and Rust dispatch encoders against separate offline queues. */
#include "mfv3d_offline.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "job_packets.h"

#include <stddef.h>
#include <stdlib.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
#include "mfv3d_cl.h"
#include "compute_reference.inc"

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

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

static struct mf_offline original, port;
static struct v3d_device_info info = {.ver = 71, .rev = 6, .qpu_count = 8};
static struct mf_device first = {.devinfo = &info, .ops = &mf_offline_ops, .backend = &original};
static struct mf_device second = {.devinfo = &info, .ops = &mf_offline_ops, .backend = &port};
static struct mf_bo code = {.offset = 0x409000, .size = 4096, .handle = 9000, .no_sync = true};
static struct mf_bo spill = {.offset = 0x900000, .size = 8192, .handle = 9001};
static struct v3d_compute_prog_data prog;
static struct mf_compute_pipeline pipeline = {.cs = {.bo = &code, .code_offset = 64, .prog_data = &prog.base}};
static unsigned checked;

static void
same_scratch(const struct mf_bo *a, const struct mf_bo *b)
{
   assert(!a == !b);
   if (!a)
      return;
   assert(a->size == b->size && a->handle == b->handle && a->offset == b->offset);
   assert(!strcmp(a->name, b->name) && !a->map == !b->map);
   if (a->map)
      assert(!memcmp(a->map, b->map, a->size));
}

static void
compare(const struct mf_compute_dispatch *dispatch, bool expected)
{
   struct mf_perf_counters a, b;
   const unsigned before = original.csd_count;
   assert(reference_compute_run(&first, dispatch) == expected);
   mf_perf_take_reset(&a);
   assert(mf_compute_run(&second, dispatch) == expected);
   mf_perf_take_reset(&b);
   assert(a.sync_bytes == b.sync_bytes && a.sync_skipped_bytes == b.sync_skipped_bytes);
   assert(original.bo_count == port.bo_count && original.last_handle == port.last_handle);
   assert(original.next_va == port.next_va && original.csd_count == port.csd_count);
   same_scratch(first.csd_unif_bo, second.csd_unif_bo);
   same_scratch(first.csd_shared_bo, second.csd_shared_bo);
   if (original.csd_count > before) {
      const struct mf_submit_csd *x = &original.csd[before], *y = &port.csd[before];
      assert(!memcmp(x->cfg, y->cfg, sizeof(x->cfg)) && x->cfg7 == y->cfg7);
      assert(x->bo_handle_count == y->bo_handle_count);
      assert(!memcmp(x->bo_handles, y->bo_handles, sizeof(x->bo_handles)));
      assert(x->bo_pre_nosync_mask == y->bo_pre_nosync_mask);
      assert(x->bo_post_nosync_mask == y->bo_post_nosync_mask);
   }
   checked++;
}

static void
groups(void)
{
   struct mf_compute_dispatch dispatch = {
      .pipeline = &pipeline, .wg_x = 19, .wg_y = 3, .wg_z = 2,
      .base_x = 17, .base_y = 12, .base_z = 23, .all_y = 71,
   };
   enum quniform_contents kinds[] = {
      QUNIFORM_CONSTANT, QUNIFORM_NUM_WORK_GROUPS, QUNIFORM_NUM_WORK_GROUPS,
      QUNIFORM_NUM_WORK_GROUPS, QUNIFORM_NUM_WORK_GROUPS, QUNIFORM_WORK_GROUP_BASE,
      QUNIFORM_WORK_GROUP_BASE, QUNIFORM_WORK_GROUP_BASE, QUNIFORM_WORK_GROUP_BASE,
      QUNIFORM_SHARED_OFFSET, QUNIFORM_SPILL_OFFSET, QUNIFORM_SPILL_SIZE_PER_THREAD,
   };
   uint32_t data[] = {0xaabbccdd, 0, 1, 2, 3, 0, 1, 2, 3, 0, 0, 0};
   prog.base.uniforms = (struct v3d_uniform_list){kinds, data, ARRAY_SIZE(data)};
   prog.shared_size = 144;
   pipeline.spill_bo = &spill;
   pipeline.spill_size_per_thread = 128;
   const uint16_t sizes[] = {1, 2, 3, 13, 16, 17, 63, 64, 65, 127, 128, 129, 255, 256};
   for (unsigned i = 0; i < ARRAY_SIZE(sizes); ++i) {
      prog.local_size[0] = sizes[i];
      prog.local_size[1] = prog.local_size[2] = 1;
      for (unsigned mode = 0; mode < 16; ++mode) {
         info.rev = mode & 1 ? 5 : 6;
         prog.can_use_supergroups = mode & 2;
         prog.base.threads = mode & 4 ? 4 : 2;
         prog.base.single_seg = mode & 8;
         prog.base.has_control_barrier = mode & 8;
         dispatch.wg_x = mode & 1 ? 19 : 65535;
         compare(&dispatch, true);
      }
   }
   prog.local_size[0] = 0;
   compare(&dispatch, false);
   dispatch.wg_x = 0;
   compare(&dispatch, true);
   prog.local_size[0] = 8;
   prog.shared_size = 0;
   pipeline.spill_bo = NULL;
   compare(&dispatch, true);
}

static void
textures(void)
{
   struct mf_bo image = {.handle = 9012, .size = 1024 * 1024, .offset = 0xe2340000, .client_mapped = true};
   struct mf_surface surface;
   struct mf_compute_dispatch d = {
      .pipeline = &pipeline, .wg_x = 7, .wg_y = 1, .wg_z = 2, .num_textures = MF_CS_MAX_TEXTURES,
   };
   enum quniform_contents kinds[] = {
      QUNIFORM_TMU_CONFIG_P0, QUNIFORM_TMU_CONFIG_P1, QUNIFORM_TEXTURE_WIDTH,
      QUNIFORM_TEXTURE_HEIGHT, QUNIFORM_TEXTURE_DEPTH, QUNIFORM_TEXTURE_ARRAY_SIZE,
      QUNIFORM_TEXTURE_LEVELS, QUNIFORM_TEXTURE_SAMPLES, QUNIFORM_TEXTURE_FIRST_LEVEL,
      QUNIFORM_TEXTURE_WIDTH, QUNIFORM_TEXTURE_LEVELS,
   };
   uint32_t data[] = {0x0f00000b, 0x0300000a, 0, 0, 0, 0, 0, 0, 0, 0xff000000, 0xff000000};
   prog.base.uniforms = (struct v3d_uniform_list){kinds, data, ARRAY_SIZE(data)};
   for (unsigned i = 0; i < MF_CS_MAX_TEXTURES; ++i) {
      d.textures[i] = (struct mf_texture_binding){
         .surface = &surface, .sampler_explicit = i >= 4, .linear_filter = i & 1, .clamp_to_edge = i & 2,
         .min_linear = i & 1, .mag_linear = i & 2, .wrap_s = i % 4, .wrap_t = (i + 1) % 4,
         .border = i % 3, .swizzle_explicit = i & 2, .swizzle = {5, 3, 4, 2},
         .min_lod = 128 + i, .max_lod = 3584 - i, .max_aniso = i - 4, .mip_filter = i % 3,
      };
   }
   for (unsigned fmt = MF_FORMAT_BGRA8_UNORM; fmt <= MF_FORMAT_ASTC_12X12_SRGB; ++fmt) {
      mf_surface_init_uif(&surface, &image, 0x80, 869, 517, fmt);
      for (unsigned mode = 0; mode < 4; ++mode) {
         surface.tiling = mode;
         surface.levels = mode ? 9 : 1;
         d.not_first = mode & 1;
         d.not_last = mode & 2;
         compare(&d, true);
      }
   }
   d.num_textures = 1;
   compare(&d, false);
}

static void
bindings(void)
{
   struct mf_bo alias = {.handle = 9120, .size = UINT32_MAX, .no_sync = true};
   struct mf_bo buffers[MF_MAX_JOB_BOS], *used[MF_MAX_JOB_BOS];
   for (unsigned i = 0; i < MF_MAX_JOB_BOS; ++i) {
      buffers[i] = (struct mf_bo){
         .handle = 9120 + i, .offset = 4096 * i, .size = (i + 1) * 4096,
         .no_sync = i & 1, .no_post_sync = i & 2, .client_mapped = i & 4, .map = i & 8 ? buffers : NULL,
      };
      used[i] = &buffers[i];
   }
   struct mf_compute_dispatch d = {
      .pipeline = &pipeline, .wg_x = 777, .wg_y = 2, .wg_z = 1,
      .used = used, .used_count = MF_MAX_JOB_BOS - 2,
   };
   d.ubo_bo[0] = &alias;
   d.ubo_bo[31] = &buffers[3];
   d.ubo_size[0] = 48;
   d.ubo_offset[31] = 128;
   d.ssbo_bo[0] = &buffers[0];
   d.ssbo_bo[63] = &buffers[4];
   d.ssbo_offset[0] = 512;
   d.ssbo_size[63] = 47;
   enum quniform_contents kinds[] = {
      QUNIFORM_UBO_ADDR, QUNIFORM_UBO_ADDR, QUNIFORM_GET_UBO_SIZE, QUNIFORM_GET_UBO_SIZE,
      QUNIFORM_SSBO_OFFSET, QUNIFORM_SSBO_OFFSET, QUNIFORM_GET_SSBO_SIZE, QUNIFORM_GET_SSBO_SIZE,
   };
   uint32_t data[] = {0x01000004, 0x20000024, 1, 32, 0, 63, 0, 63};
   prog.base.uniforms = (struct v3d_uniform_list){kinds, data, ARRAY_SIZE(data)};
   for (unsigned i = 0; i < 16; ++i) {
      d.ssbo_readonly_mask = i & 1 ? UINT64_MAX : 0;
      d.used_written = i & 2;
      d.not_first = i & 4;
      d.not_last = i & 8;
      compare(&d, true);
   }
   d.used_count++;
   compare(&d, false);
   d.used_count = 0;
   const enum quniform_contents failures[] = {
      QUNIFORM_UBO_ADDR, QUNIFORM_GET_UBO_SIZE, QUNIFORM_SSBO_OFFSET, QUNIFORM_GET_SSBO_SIZE,
      QUNIFORM_SHARED_OFFSET, QUNIFORM_SPILL_OFFSET, QUNIFORM_UNIFORM,
   };
   for (unsigned i = 0; i < ARRAY_SIZE(failures); ++i) {
      kinds[0] = failures[i];
      data[0] = 500;
      compare(&d, false);
   }
}

static void
growth(void)
{
   static enum quniform_contents kinds[4097];
   static uint32_t data[ARRAY_SIZE(kinds)];
   for (unsigned i = 0; i < ARRAY_SIZE(data); ++i)
      data[i] = 0xfade0000 | i;
   struct mf_compute_dispatch d = {.pipeline = &pipeline, .wg_x = 1, .wg_y = 1, .wg_z = 1};
   const uint32_t counts[] = {0, 1, 63, 64, 65, 512, 513, 4097, 64, 0};
   for (unsigned i = 0; i < ARRAY_SIZE(counts); ++i) {
      prog.base.uniforms = (struct v3d_uniform_list){kinds, data, counts[i]};
      compare(&d, true);
   }
}

int
main(void)
{
   mf_offline_init(&original);
   mf_offline_init(&port);
   compare(NULL, false);
   groups();
   textures();
   bindings();
   growth();
   mf_bo_destroy(&first, first.csd_unif_bo);
   mf_bo_destroy(&second, second.csd_unif_bo);
   mf_bo_destroy(&first, first.csd_shared_bo);
   mf_bo_destroy(&second, second.csd_shared_bo);
   assert(!original.bo_count && !port.bo_count);
   printf("%u compute dispatches matched\n", checked);
}
