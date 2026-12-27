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

void mf_job_add_bo(struct mf_job *job, struct mf_bo *bo);

static uint32_t
mf_cl_offset(const struct mf_cl *cl)
{
   return (uint32_t)(cl->next - cl->base);
}

#include "job_reference.inc"

extern void pectin_v3d_merge_coverage(struct mf_job *job, struct mf_job *part);
extern uint32_t pectin_v3d_surface_ub_pad(uint32_t height, enum mf_format format);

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

int
main(void)
{
   check_submission();
   check_buffers();
   check_coverage();
   check_formats();
   check_refusals();
   printf("%u mip layouts and %u TFU descriptors matched\n", layouts, transfers);
}
