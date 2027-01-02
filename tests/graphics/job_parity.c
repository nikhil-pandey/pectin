/* Compare each native descriptor against Rust using the same borrowed BOs. */
#include "mfv3d.h"
#include <assert.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
#include "grid.h"
#include "util/format_rgb9e5.h"

#include "mfv3d_offline.h"
#include "broadcom/common/v3d_device_info.h"

/* The native reference uses Mesa's generated packers with its own BO list. */
#include "job_packets.h"
#define mf_job_add_bo reference_job_add_bo
#define mf_cl_reserve reference_cl_reserve
#include "mfv3d_cl.h"
#undef mf_job_add_bo

#include "job_reference.inc"
#undef mf_cl_reserve

static void
same_list(const struct mf_cl *a, const struct mf_cl *b)
{
   assert(a->size == b->size && mf_cl_offset(a) == mf_cl_offset(b));
   assert(a->base == a->bo->map && b->base == b->bo->map);
   assert(!memcmp(a->base, b->base, mf_cl_offset(a)));
}

static void
same_job(const struct mf_job *a, const struct mf_job *b)
{
   assert(a->failed == b->failed && a->pooled == b->pooled);
   assert(a->bcl.job == a && a->rcl.job == a && a->indirect.job == a);
   assert(b->bcl.job == b && b->rcl.job == b && b->indirect.job == b);
   same_list(&a->bcl, &b->bcl);
   same_list(&a->rcl, &b->rcl);
   same_list(&a->indirect, &b->indirect);
   assert(a->bo_count == b->bo_count && a->draws_at == b->draws_at);
   for (uint32_t i = 0; i < a->bo_count; ++i) {
      const struct mf_bo *x = a->bos[i], *y = b->bos[i];
      assert(x->size == y->size && x->handle == y->handle && x->offset == y->offset);
      assert(x->no_sync == y->no_sync && x->upload_bytes == y->upload_bytes);
      assert(!strcmp(x->name, y->name));
   }
   assert(a->width == b->width && a->height == b->height);
   assert(a->tile_w == b->tile_w && a->tile_h == b->tile_h);
   assert(a->draw_tiles_x == b->draw_tiles_x && a->draw_tiles_y == b->draw_tiles_y);
   assert(a->has_color == b->has_color && a->has_color1 == b->has_color1);
   assert(!memcmp(&a->color, &b->color, sizeof(a->color)));
   assert(!memcmp(&a->color1, &b->color1, sizeof(a->color1)));
   assert(a->load == b->load && !memcmp(a->clear_color, b->clear_color, sizeof(a->clear_color)));
   assert(a->has_zs == b->has_zs && a->zs_format == b->zs_format);
   assert(a->clear_depth == b->clear_depth && a->clear_stencil == b->clear_stencil);
   for (unsigned i = 0; i < 2; ++i) {
      const struct mf_zs_target *x = &a->zs[i], *y = &b->zs[i];
      assert(!memcmp(&x->surf, &y->surf, sizeof(x->surf)));
      assert(x->layer_stride == y->layer_stride && x->load == y->load && x->store == y->store);
   }
   assert(a->layers == b->layers && a->msaa == b->msaa);
   assert(a->general == b->general && a->nrt == b->nrt);
   for (uint32_t i = 0; i < a->nrt; ++i) {
      const struct mf_rt_target *x = &a->rt[i], *y = &b->rt[i];
      assert(x->load == y->load && x->store == y->store && x->layer_stride == y->layer_stride);
      assert(!memcmp(&x->surf, &y->surf, sizeof(x->surf)));
      assert(!memcmp(&x->resolve, &y->resolve, sizeof(x->resolve)));
      assert(!memcmp(x->clear, y->clear, sizeof(x->clear)));
   }
   assert(a->draw_count == b->draw_count && a->cover_draws == b->cover_draws);
   assert(!memcmp(a->cover_touch, b->cover_touch, sizeof(a->cover_touch)));
   assert(!memcmp(&a->store_bounds, &b->store_bounds, sizeof(a->store_bounds)));
}

static unsigned completed;

static void
same_end(struct mf_job *a, struct mf_job *b, bool expected)
{
   struct mf_submit_cl x, y;
   struct mf_perf_counters first, second;
   memset(&x, 0x86, sizeof(x));
   memset(&y, 0x95, sizeof(y));
   mf_perf_take_reset(&first);
   assert(reference_job_end(a, &x) == expected);
   mf_perf_take_reset(&first);
   assert(mf_job_end(b, &y) == expected);
   mf_perf_take_reset(&second);
   same_job(a, b);
   assert(!memcmp(&x, &y, sizeof(x)));
   assert(a->perf_st_emit == b->perf_st_emit && a->perf_st_grid == b->perf_st_grid);
   assert(a->perf_sync_bytes == b->perf_sync_bytes && a->perf_skip_bytes == b->perf_skip_bytes);
   assert(first.sync_bytes == second.sync_bytes && first.sync_skipped_bytes == second.sync_skipped_bytes);
   ++completed;
}

static void
check_rendering(struct mf_device *da, struct mf_device *db, struct mf_job_pool *pa, struct mf_job_pool *pb)
{
   struct mf_bo first = {.handle = 8000, .offset = 0x60100000};
   struct mf_bo second = {.handle = 8001, .offset = 0x70100000};
   struct mf_surface image, resolve;
   mf_surface_init_uif(&image, &first, 1024, 640, 480, MF_FORMAT_BGRA8_UNORM);
   mf_surface_init_raster(&resolve, &second, 64, 640, 480, 2560, MF_FORMAT_BGRA8_UNORM);
   struct mf_job a, b;
   const double colors[][4] = {
      {0, 0.3f, 0.5, 1}, {-1.0, -0.5, 0.125, 0.875}, {1.001, -123, 16.25, 123456.875},
      {0x1p-25, 0x1.8p-24, 0x1p-14, 0x1.002p0}, {1e10, -1e10, 65504, 65520},
      /* The middle BGR10_XR channel rounds to 2 with FMA and 3 without. */
      {-0x1.7efefefefeff1p-1, -0x1.7efefefefeff0p-1, -0x1.7efefefefefefp-1, 1},
   };
   for (uint32_t fmt = MF_FORMAT_BGRA8_UNORM; fmt <= MF_FORMAT_RGB9E5; ++fmt) {
      if (fmt > MF_FORMAT_RGBA8_SNORM && fmt != MF_FORMAT_RGB9E5)
         continue;
      struct mf_rt_target rt = {.surf = image, .store = true, .load = MF_LOAD_CLEAR};
      rt.surf.format = fmt;
      for (uint32_t i = 0; i < ARRAY_SIZE(colors); ++i) {
         memcpy(rt.clear, colors[i], sizeof(rt.clear));
         assert(reference_job_begin_targets(da, &a, pa, &rt, 1, 640, 480, 1));
         assert(mf_job_begin_targets(db, &b, pb, &rt, 1, 640, 480, 1));
         same_end(&a, &b, true);
         reference_job_destroy(&a);
         mf_job_destroy(&b);
      }
   }

   /* The render pass can replace its resolve target after setup. */
   struct mf_rt_target rt = {.surf = image, .load = MF_LOAD_LOAD};
   assert(reference_job_begin_targets(da, &a, pa, &rt, 1, 640, 480, 4));
   assert(mf_job_begin_targets(db, &b, pb, &rt, 1, 640, 480, 4));
   a.rt[0].resolve = b.rt[0].resolve = resolve;
   const uint32_t before = a.bo_count;
   same_end(&a, &b, true);
   assert(b.bo_count == before + 1 && b.bos[before] == &second);
   reference_job_destroy(&a);
   mf_job_destroy(&b);

   /* Separate depth and stencil on two layers, with independent loads and stores. */
   struct mf_zs_target zs[2] = {{.layer_stride = 655360}, {.layer_stride = 327680}};
   mf_surface_init_uif(&zs[0].surf, &first, 1024, 640, 480, MF_FORMAT_D16);
   mf_surface_init_raster(&zs[1].surf, &second, 128, 640, 480, 640, MF_FORMAT_S8);
   for (unsigned mode = 0; mode < 16; ++mode) {
      zs[0].load = mode & 1;
      zs[0].store = mode & 2;
      zs[1].load = mode & 4;
      zs[1].store = mode & 8;
      assert(reference_job_begin_targets_layers(da, &a, pa, NULL, 0, 640, 480, 1, 2));
      assert(mf_job_begin_targets_layers(db, &b, pb, NULL, 0, 640, 480, 1, 2));
      reference_job_set_zs_targets(&a, zs, MF_FORMAT_D16, 0.25f, 0x82);
      mf_job_set_zs_targets(&b, zs, MF_FORMAT_D16, 0.25f, 0x82);
      same_end(&a, &b, true);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }

   const struct mf_rect rect = {99, 31, 203, 173};
   for (unsigned draws = 0; draws < 2; ++draws) {
      assert(reference_job_begin_pooled(da, &a, pa, &image, MF_LOAD_LOAD, NULL));
      assert(mf_job_begin_pooled(db, &b, pb, &image, MF_LOAD_LOAD, NULL));
      a.draw_count = b.draw_count = draws;
      if (draws) {
         assert(reference_job_copy(&a, &resolve, &rect, 1));
         assert(mf_job_copy(&b, &resolve, &rect, 1));
      } else {
         assert(reference_job_copy_only(&a, &resolve, &rect, 1));
         assert(mf_job_copy_only(&b, &resolve, &rect, 1));
      }
      same_end(&a, &b, true);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }

   /* Sparse general passes and both groups of compositor coverage. */
   rt.store = true;
   for (unsigned mode = 0; mode < 16; ++mode) {
      if (mode & 1) {
         assert(reference_job_begin_targets(da, &a, pa, &rt, 1, 640, 480, 1));
         assert(mf_job_begin_targets(db, &b, pb, &rt, 1, 640, 480, 1));
      } else {
         assert(reference_job_begin_pooled(da, &a, pa, &image, MF_LOAD_LOAD, NULL));
         assert(mf_job_begin_pooled(db, &b, pb, &image, MF_LOAD_LOAD, NULL));
      }
      a.draw_count = b.draw_count = 1;
      a.counted = b.counted = mode & 2;
      a.tile_cover = b.tile_cover = true;
      a.render_bbox_only = b.render_bbox_only = true;
      a.bb_x1 = b.bb_x1 = 505;
      a.bb_y1 = b.bb_y1 = 199;
      const struct mf_rect touch[] = {{1, 1, 50, 50}, {128, 64, 320, 128}};
      reference_job_cover(&a, touch, mode & 4 ? 2 : 0, &touch[1], mode & 8 ? 1 : 0);
      mf_job_cover(&b, touch, mode & 4 ? 2 : 0, &touch[1], mode & 8 ? 1 : 0);
      same_end(&a, &b, true);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }

   /* Exercise each cursor on overflow, including successful smaller packets
    * after a failed reservation. Both paths must leave the submit zeroed. */
   for (unsigned which = 0; which < 3; ++which) {
      assert(reference_job_begin_pooled(da, &a, pa, &image, MF_LOAD_LOAD, NULL));
      assert(mf_job_begin_pooled(db, &b, pb, &image, MF_LOAD_LOAD, NULL));
      a.draw_count = b.draw_count = 1;
      if (which == 0)
         a.bcl.size = b.bcl.size = mf_cl_offset(&a.bcl);
      if (which == 1)
         a.rcl.size = b.rcl.size = 51;
      if (which == 2)
         a.indirect.size = b.indirect.size = 20;
      same_end(&a, &b, false);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }
}

static void
check_setup(void)
{
   static struct mf_offline first, second;
   mf_offline_init(&first);
   mf_offline_init(&second);
   struct v3d_device_info info = {.ver = 71, .cle_readahead = 512};
   struct mf_device da = {.devinfo = &info, .ops = &mf_offline_ops, .backend = &first};
   struct mf_device db = {.devinfo = &info, .ops = &mf_offline_ops, .backend = &second};
   struct mf_job_pool pa = {.bcl_size = 8192, .indirect_size = 16384}, pb = pa;
   struct mf_bo color = {.handle = 7000}, resolve = {.handle = 7131};
   struct mf_surface s, z;
   mf_surface_init_raster(&s, &color, 128, 320, 177, 1280, MF_FORMAT_RGBA8_UNORM);
   mf_surface_init_raster(&z, &resolve, 0, 320, 177, 1280, MF_FORMAT_D24S8);
   struct mf_job a, b, part_a, part_b;
   const float clear[4] = {0.5f, 0.25f, 0.75f, 1};
   assert(reference_job_begin(&da, &a, &s, MF_LOAD_CLEAR, clear));
   assert(mf_job_begin(&db, &b, &s, MF_LOAD_CLEAR, clear));
   same_job(&a, &b);
   struct mf_rt_target rts[MF_MAX_RTS] = {
      {.surf = s, .load = MF_LOAD_LOAD, .store = true, .layer_stride = 65536},
   };
   assert(reference_job_begin_targets(&da, &part_a, &pa, rts, 1, 320, 177, 1));
   assert(mf_job_begin_targets(&db, &part_b, &pb, rts, 1, 320, 177, 1));
   assert(!reference_job_call(&a, &part_a) && !mf_job_call(&b, &part_b));
   part_a.draw_count = part_b.draw_count = 1;
   part_a.render_bbox_only = part_b.render_bbox_only = true;
   part_a.bb_x1 = part_b.bb_x1 = 126;
   part_a.bb_y1 = part_b.bb_y1 = 75;
   assert(reference_job_call(&a, &part_a) && mf_job_call(&b, &part_b));
   same_job(&a, &b);
   same_job(&part_a, &part_b);
   same_end(&a, &b, true);
   reference_job_destroy(&a);
   mf_job_destroy(&b);
   reference_job_destroy(&part_a);
   mf_job_destroy(&part_b);

   assert(reference_job_begin_pooled(&da, &a, &pa, &s, MF_LOAD_LOAD, NULL));
   assert(mf_job_begin_pooled(&db, &b, &pb, &s, MF_LOAD_LOAD, NULL));
   same_job(&a, &b);
   same_end(&a, &b, true);
   reference_job_destroy(&a);
   mf_job_destroy(&b);
   assert(reference_job_begin_depth_only(&da, &a, &pa, &z, MF_LOAD_CLEAR, true, 0.75f, 21));
   assert(mf_job_begin_depth_only(&db, &b, &pb, &z, MF_LOAD_CLEAR, true, 0.75f, 21));
   same_job(&a, &b);
   same_end(&a, &b, true);
   reference_job_destroy(&a);
   mf_job_destroy(&b);
   struct mf_surface wide = s;
   wide.format = MF_FORMAT_RGBA16F;
   wide.bo = &resolve;
   assert(reference_job_begin_pooled_mrt(&da, &a, &pa, &wide, &s, MF_LOAD_CLEAR, clear));
   assert(mf_job_begin_pooled_mrt(&db, &b, &pb, &wide, &s, MF_LOAD_CLEAR, clear));
   same_job(&a, &b);
   same_end(&a, &b, true);
   reference_job_destroy(&a);
   mf_job_destroy(&b);

   /* Include both MSAA resolve refusals and empty slots before the final target. */
   rts[0].resolve = s;
   rts[0].resolve.bo = &resolve;
   rts[7].surf = wide;
   for (unsigned fmt = MF_FORMAT_BGRA8_UNORM; fmt <= MF_FORMAT_RGBA8_SNORM; ++fmt) {
      rts[0].surf.format = fmt;
      bool ok = reference_job_begin_targets(&da, &a, &pa, rts, MF_MAX_RTS, 320, 177, 4);
      assert(mf_job_begin_targets(&db, &b, &pb, rts, MF_MAX_RTS, 320, 177, 4) == ok);
      same_job(&a, &b);
      same_end(&a, &b, ok);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }
   const uint32_t layers[] = {0, 2, MF_MAX_LAYERS, 1};
   for (unsigned i = 0; i < ARRAY_SIZE(layers); ++i) {
      assert(reference_job_begin_targets_layers(&da, &a, &pa, rts, 2, 64, 32, 1, layers[i]));
      assert(mf_job_begin_targets_layers(&db, &b, &pb, rts, 2, 64, 32, 1, layers[i]));
      same_job(&a, &b);
      same_end(&a, &b, true);
      reference_job_destroy(&a);
      mf_job_destroy(&b);
   }
   assert(!mf_job_begin_targets_layers(&db, &b, &pb, rts, 1, 64, 32, 4, 2));
   assert(!mf_job_begin_targets_layers(&db, &b, &pb, rts, 1, 64, 32, 1, MF_MAX_LAYERS + 1));
   assert(!mf_job_begin_targets(&db, &b, &pb, rts, MF_MAX_RTS + 1, 64, 32, 1));
   assert(!mf_job_begin_targets(&db, &b, &pb, rts, 1, 64, 32, 2));
   assert(!mf_job_begin_targets(&db, &b, &pb, NULL, 0, 64, 0, 1));
   check_rendering(&da, &db, &pa, &pb);
   reference_job_pool_finish(&da, &pa);
   mf_job_pool_finish(&db, &pb);
   assert(!first.bo_count && !second.bo_count);
}

int
main(void)
{
   check_setup();
   printf("%u render lists matched\n", completed);
}
