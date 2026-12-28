/* Compare each native descriptor against Rust using the same borrowed BOs. */
#include "mfv3d.h"
#include <assert.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define UNREACHABLE(message) abort()
#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#include "mesa_job.h"
#define pectin_grid reference_grid
#include "grid.h"
#include "util/format_rgb9e5.h"

void mf_job_add_bo(struct mf_job *job, struct mf_bo *bo);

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
#undef pectin_grid

#include "grid_cases.h"

extern PectinGrid pectin_grid(uint32_t x, uint32_t y, uint32_t budget);

_Static_assert(sizeof(PectinGrid) == 16 && _Alignof(PectinGrid) == 4, "supertile grid");
_Static_assert(offsetof(PectinGrid, width) == 0 && offsetof(PectinGrid, height) == 4 &&
               offsetof(PectinGrid, columns) == 8 && offsetof(PectinGrid, rows) == 12, "grid fields");

static PectinGrid
checked_grid(uint32_t x, uint32_t y, uint32_t budget)
{
   const PectinGrid expected = reference_grid(x, y, budget);
   const PectinGrid actual = pectin_grid(x, y, budget);
   assert(!memcmp(&actual, &expected, sizeof(actual)));
   return actual;
}

extern void pectin_v3d_merge_coverage(struct mf_job *job, struct mf_job *part);
extern uint32_t pectin_v3d_surface_ub_pad(uint32_t height, enum mf_format format);
extern uint16_t pectin_v3d_half(float value);

#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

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

static unsigned layouts, transfers;

static void
check_transfer(struct mf_surface *src, struct mf_surface *dst)
{
   struct mf_submit_tfu a, b;
   struct mf_perf_counters perf_a, perf_b;
   memset(&a, 0x78, sizeof(a));
   memset(&b, 0x78, sizeof(b));
   bool ok = reference_tfu_raster_to_uif(NULL, src, dst, &a);
   mf_perf_take_reset(&perf_a);
   assert(mf_tfu_raster_to_uif(NULL, src, dst, &b) == ok);
   mf_perf_take_reset(&perf_b);
   assert(!memcmp(&a, &b, sizeof(a)));
   assert(perf_a.sync_bytes == perf_b.sync_bytes && perf_a.sync_skipped_bytes == perf_b.sync_skipped_bytes);
   transfers++;
}

static void
check_layout(enum mf_format fmt, uint32_t width, uint32_t height, uint32_t levels)
{
   struct mf_bo a = {.handle = 81, .offset = 0x32000, .size = 4096, .client_mapped = true};
   struct mf_bo b = {.handle = 17, .offset = 0x70000, .size = 8192, .map = &b};
   struct mf_surface src, src_ref, dst, dst_ref;
   const uint32_t stride = width * reference_format_cpp(fmt);
   reference_surface_init_raster(&src_ref, &a, 0x140, width, height, stride, fmt);
   mf_surface_init_raster(&src, &a, 0x140, width, height, stride, fmt);
   assert(!memcmp(&src, &src_ref, sizeof(src)));
   assert(reference_surface_uif_size_fmt(width, height, fmt) == mf_surface_uif_size_fmt(width, height, fmt));
   assert(reference_surface_uif_size(width, height) == mf_surface_uif_size(width, height));
   reference_surface_init_uif(&dst_ref, &b, 0x40, width, height, fmt);
   mf_surface_init_uif(&dst, &b, 0x40, width, height, fmt);
   assert(!memcmp(&dst, &dst_ref, sizeof(dst)));
   assert(surface_ub_pad(&dst_ref) == pectin_v3d_surface_ub_pad(height, fmt));
   check_transfer(&src, &dst);

   struct mf_miptree tree, ref;
   memset(&tree, 0xac, sizeof(tree));
   bool valid = reference_miptree_layout(&ref, width, height, fmt, levels);
   assert(mf_miptree_layout(&tree, width, height, fmt, levels) == valid);
   assert(!memcmp(&tree, &ref, sizeof(tree)));
   layouts++;
   if (!valid)
      return;
   for (uint32_t i = 0; i < levels; i++) {
      reference_surface_init_miptree_level(&dst_ref, &b, 0x1000, &ref, i, fmt);
      mf_surface_init_miptree_level(&dst, &b, 0x1000, &tree, i, fmt);
      assert(!memcmp(&dst, &dst_ref, sizeof(dst)));
      src.width = dst.width;
      src.height = dst.height;
      a.no_sync = i & 1;
      b.no_sync = i & 2;
      b.no_post_sync = i & 4;
      src.bo = i & 8 ? &b : &a;
      check_transfer(&src, &dst);
   }
}

static void
check_formats(void)
{
   /* Check both signs and all exponents at half-precision rounding boundaries. */
   const uint32_t fractions[] = {0, 1, 0xfff, 0x1000, 0x1001, 0x3000, 0x7ff000, 0x7fffff};
   for (uint32_t high = 0; high < 512; ++high) {
      for (unsigned i = 0; i < ARRAY_SIZE(fractions); ++i) {
         uint32_t bits = (high << 23) | fractions[i];
         float value;
         memcpy(&value, &bits, sizeof(value));
         assert(pectin_v3d_half(value) == f32_to_f16(value));
      }
   }

   static const uint32_t sizes[] = {
      0, 1, 2, 4, 7, 8, 15, 16, 17, 31, 32, 33, 64, 65, 129, 208, 209, 248,
      256, 257, 512, 1080, 1920, 3840, 16384, UINT32_MAX,
   };
   for (unsigned fmt = MF_FORMAT_BGRA8_UNORM; fmt <= MF_FORMAT_ASTC_12X12_SRGB + 1; fmt++) {
      struct mf_block a = reference_format_block(fmt), b = mf_format_block(fmt);
      assert(a.width == b.width && a.height == b.height);
      assert(reference_format_cpp(fmt) == mf_format_cpp(fmt));
      assert(reference_format_blends(fmt) == mf_format_blends(fmt));
      assert(reference_format_tlb_resolvable(fmt) == mf_format_tlb_resolvable(fmt));
      for (size_t i = 0; i < ARRAY_SIZE(sizes); ++i)
         for (size_t j = 0; j < ARRAY_SIZE(sizes); ++j)
            check_layout(fmt, sizes[i], sizes[j], (i + j) % (MF_MAX_LEVELS + 2));
   }
}

static void
check_refusals(void)
{
   struct mf_bo a = {.handle = 17, .size = UINT32_MAX, .client_mapped = true};
   struct mf_bo b = {.handle = 18, .size = 0, .client_mapped = true};
   struct mf_surface src, dst;
   mf_surface_init_raster(&src, &a, 0, 640, 480, 2560, MF_FORMAT_RGBA8_UNORM);
   mf_surface_init_uif(&dst, &b, 0, 640, 480, MF_FORMAT_R32_UINT);
   check_transfer(&src, &dst);
   check_transfer(&dst, &src);
   check_transfer(&src, &src);
   dst.width++;
   check_transfer(&src, &dst);
   dst.width--;
   src.stride++;
   check_transfer(&src, &dst);
   src.stride--;
   dst.format = MF_FORMAT_RGBA16F;
   check_transfer(&src, &dst);
}

static void
same_coverage(const struct mf_job *a, const struct mf_job *b)
{
   assert(a->cover_draws == b->cover_draws);
   assert(!memcmp(a->cover_touch, b->cover_touch, sizeof(a->cover_touch)));
   assert(!memcmp(a->cover_full, b->cover_full, sizeof(a->cover_full)));
   assert(a->bb_x0 == b->bb_x0 && a->bb_y0 == b->bb_y0 && a->bb_x1 == b->bb_x1 && a->bb_y1 == b->bb_y1);
   assert(reference_job_render_px(a) == mf_job_render_px(b));
   assert(a->bo_count == b->bo_count && a->failed == b->failed);
   assert(!memcmp(a->bos, b->bos, sizeof(a->bos)));
   assert(a->has_copy == b->has_copy && a->copy_only == b->copy_only);
   assert(!memcmp(&a->copy, &b->copy, sizeof(a->copy)));
}

static void
check_coverage(void)
{
   struct mf_bo color = {.handle = 1}, dest = {.handle = 2};
   const uint32_t sizes[][2] = {{1, 1}, {65, 127}, {1280, 720}, {3840, 2160}, {16384, 16384}};
   for (unsigned i = 0; i < ARRAY_SIZE(sizes); ++i) {
      const int w = sizes[i][0], h = sizes[i][1];
      for (uint32_t tile = 8; tile <= 64; tile *= 2) {
         struct mf_job a = {
            .width = w, .height = h, .tile_w = tile, .tile_h = 32,
            .draw_tiles_x = DIV_ROUND_UP_U(w, tile), .draw_tiles_y = DIV_ROUND_UP_U(h, 32),
            .has_color = true, .tile_cover = true, .render_bbox_only = true, .load = MF_LOAD_LOAD,
         };
         mf_surface_init_raster(&a.color, &color, 0, w, h, 4 * w, MF_FORMAT_BGRA8_UNORM);
         struct mf_surface copy = a.color;
         copy.bo = &dest;
         struct mf_job b = a;
         const struct mf_rect r[] = {
            {-40, -30, 1, 1}, {w - 1, h - 1, w + 10, h + 10}, {w, 0, w + 1, h},
            {0, 0, w / 2, h}, {w / 2, 0, w, h}, {w / 3, 0, w, h}, {0, 0, w, h},
         };
         assert(!mf_job_copy(&b, &copy, r, 2));
         assert(mf_job_copy_only(&b, &copy, r, 2) == reference_job_copy_only(&a, &copy, r, 2));
         same_coverage(&a, &b);
         a.has_copy = b.has_copy = a.copy_only = b.copy_only = false;
         for (unsigned n = 0; n < ARRAY_SIZE(r); ++n) {
            a.draw_count++;
            b.draw_count++;
            for (unsigned q = 0; q < ARRAY_SIZE(r); ++q)
               assert(reference_job_touches(&a, &r[q]) == mf_job_touches(&b, &r[q]));
            reference_job_cover(&a, r, n, r + 3, n % 4);
            mf_job_cover(&b, r, n, r + 3, n % 4);
            same_coverage(&a, &b);
            for (unsigned q = 0; q < ARRAY_SIZE(r); ++q)
               assert(reference_job_touches(&a, &r[q]) == mf_job_touches(&b, &r[q]));
         }
         assert(mf_job_copy(&b, &copy, r, ARRAY_SIZE(r)) == reference_job_copy(&a, &copy, r, ARRAY_SIZE(r)));
         same_coverage(&a, &b);
         assert(!mf_job_copy(&b, &copy, NULL, 0));
         for (unsigned mode = 0; mode < 3; ++mode) {
            struct mf_job first = a, second = b;
            first.tile_cover = second.tile_cover = mode != 0;
            if (mode == 1) {
               memset(first.cover_touch, 0, sizeof(first.cover_touch));
               memset(second.cover_touch, 0, sizeof(second.cover_touch));
            }
            reference_merge_coverage(&a, &first);
            pectin_v3d_merge_coverage(&b, &second);
            assert(!memcmp(&first.store_bounds, &second.store_bounds, sizeof(first.store_bounds)));
            same_coverage(&a, &b);
         }
      }
   }
}

static void
check_buffers(void)
{
   struct mf_job a = {0}, b = {0};
   struct mf_bo bos[MF_MAX_JOB_BOS + 3] = {0};
   uint8_t storage[128] = {0};
   a.bcl = b.bcl = (struct mf_cl){.base = storage, .next = storage + 16, .size = 128};
   a.indirect = b.indirect = (struct mf_cl){.base = storage, .next = storage + 32, .size = 128};
   for (uint32_t bytes = 0; bytes < 130; ++bytes) {
      assert(mf_job_has_room(&b, bytes, 4) == reference_job_has_room(&a, bytes, 4));
      assert(mf_job_has_room(&b, 4, bytes) == reference_job_has_room(&a, 4, bytes));
   }
   struct mf_surface s = {.bo = &bos[0], .format = MF_FORMAT_D24S8};
   reference_job_set_zs(&a, &s, MF_FORMAT_D16, MF_LOAD_LOAD, true, 0.125f, 6);
   mf_job_set_zs(&b, &s, MF_FORMAT_D16, MF_LOAD_LOAD, true, 0.125f, 6);
   assert(a.has_zs == b.has_zs && a.zs_format == b.zs_format);
   assert(a.clear_depth == b.clear_depth && a.clear_stencil == b.clear_stencil);
   assert(!memcmp(&a.zs[0].surf, &b.zs[0].surf, sizeof(s)));
   assert(a.zs[0].load == b.zs[0].load && a.zs[0].store == b.zs[0].store);
   for (unsigned i = 0; i < ARRAY_SIZE(bos); ++i) {
      bos[i].handle = i > 1 ? i - (i == 4) : 0;
      reference_job_add_bo(&a, &bos[i]);
      mf_job_add_bo(&b, &bos[i]);
      same_coverage(&a, &b);
   }
   assert(a.failed && !mf_job_has_room(&b, 1, 1));
   a.pooled = b.pooled = true;
   a.tile_alloc = b.tile_alloc = &bos[1];
   reference_job_destroy(&a);
   mf_job_destroy(&b);
   assert(a.tile_alloc == b.tile_alloc && !a.tile_alloc);
   struct mf_job_pool p = {.tiles = 1, .bcl_size = 2}, q = p;
   reference_job_pool_finish(NULL, &p);
   mf_job_pool_finish(NULL, &q);
   assert(!memcmp(&p, &q, sizeof(p)));
}

extern bool pectin_v3d_finish_submission(struct mf_job *job, struct mf_submit_cl *submit,
                                         uint32_t bcl_start, uint32_t bcl_end);

static void
check_submission(void)
{
   struct mf_bo bos[MF_MAX_JOB_BOS] = {0};
   uint8_t commands[256];
   struct mf_job job = {
      .bcl_bo = &bos[0], .rcl_bo = &bos[1], .indirect_bo = &bos[2],
      .tile_alloc = &bos[3], .tile_state = &bos[4],
      .bcl = {.base = commands, .next = commands + 20},
      .rcl = {.base = commands, .next = commands + 45},
      .indirect = {.base = commands, .next = commands},
   };
   for (unsigned i = 0; i < MF_MAX_JOB_BOS; i++) {
      bos[i] = (struct mf_bo){
         .handle = i + 1, .offset = 8192 * i, .size = i == 33 ? UINT32_MAX : 4096 * i,
         .no_sync = i & 1, .client_mapped = i & 2, .map = (i & 4) ? commands : NULL,
         .upload_bytes = (i & 8) ? i * 200 : 0,
      };
      mf_job_add_bo(&job, &bos[i]);
   }
   struct mf_submit_cl a, b;
   memset(&a, 0, sizeof(a));
   memset(&b, 0, sizeof(b));
   assert(reference_finish_submission(&job, &a, 0x1000, 0x1014));
   const uint64_t synced = job.perf_sync_bytes, skipped = job.perf_skip_bytes;
   for (unsigned i = 0; i < 3; ++i)
      bos[i].upload_bytes = 0;
   assert(pectin_v3d_finish_submission(&job, &b, 0x1000, 0x1014));
   assert(!memcmp(&a, &b, sizeof(a)));
   assert(job.perf_sync_bytes == synced && job.perf_skip_bytes == skipped);
   struct mf_perf_counters perf;
   mf_perf_take_reset(&perf);
   assert(perf.sync_bytes == 2 * synced && perf.sync_skipped_bytes == 2 * skipped);
}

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
   test_supertile_grid(checked_grid);
   check_setup();
   check_submission();
   check_buffers();
   check_coverage();
   check_formats();
   check_refusals();
   printf("%u render lists matched\n", completed);
   printf("%u mip layouts and %u TFU descriptors matched\n", layouts, transfers);
}
