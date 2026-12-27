/* Native surface wrappers, staged snapshots and GPU buffer reuse. */
#include "storage.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "storage_reference.inc"

static struct mf_bo buffers[8];

static void
check_targets(void)
{
   for (int fmt = 0; fmt <= MFWS_FMT_RG16U; ++fmt) {
      const struct pectin_raster_storage r = pectin_raster_storage(fmt, UINT32_MAX - 1, 19);
      assert(r.format == reference_format(fmt) && r.separate_alpha == (fmt == MFWS_FMT_XR10_2P));
      assert(r.alpha_offset == 17 && r.twin == (fmt == MFWS_FMT_RGBA16F));
   }
   for (unsigned flags = 0; flags < 16; ++flags) {
      struct mfws_surface s;
      s.handle = flags & 1;
      s.va = 0x100000;
      s.len = 4096;
      s.gpu_clean = flags & 2;
      s.no_post_sync = flags & 4;
      const bool twin = flags & 8;
      const struct mf_bo bo = pectin_wrap_target(target_storage(&s), twin);
      assert(bo.handle == s.handle && bo.offset == s.va && bo.size == s.len);
      assert(bo.no_sync == !!s.gpu_clean && bo.no_post_sync == !!s.no_post_sync);
      assert(bo.client_mapped == (twin || s.handle) && !bo.map && !bo.surface_id);
      assert(!bo.shared_read && !bo.binning && !bo.upload_bytes);
      assert(!strcmp(bo.name, twin ? "ws_bgra" : "ws_target"));
   }
}

static void
check_foreign(void)
{
   struct pectin_foreign sources = {0};
   struct pectin_history expected = {0}, actual = {0};
   for (unsigned i = 0; i < 256; ++i) {
      /* Same handle at two VAs, stale generations, reused and full tables. */
      const unsigned key = i % 43;
      const bool clean = (i % 3) == 0;
      const struct mfws_surface s = {
         .handle = 1 + key / 2, .va = 4096 * (1 + key), .gen = key + (key % 2 ? i : 0),
         .len = (i + 1) * 256, .surface_id = i + 200,
      };
      const struct mf_bo *ref = reference_bo(&s, clean);
      const uint32_t index = pectin_wrap_source(&sources, (struct pectin_client){
         .handle = s.handle, .va = s.va, .size = s.len, .surface_id = s.surface_id,
         .generation = s.gen, .clean = clean,
      });
      assert(sources.count == reference_table.count);
      if (!ref) {
         assert(index == UINT32_MAX);
         continue;
      }
      assert(index == (uint32_t)(ref - reference_table.buffers));
      const struct mf_bo *bo = &sources.buffers[index];
      assert(bo->handle == ref->handle && bo->offset == ref->offset && bo->size == ref->size);
      assert(bo->surface_id == ref->surface_id && bo->no_sync == ref->no_sync && bo->no_post_sync);
      assert(!bo->map && bo->client_mapped && !strcmp(bo->name, ref->name));
      assert(sources.generations[index] == reference_table.generations[index]);
   }
   for (uint32_t i = 0; i < reference_table.count; ++i) {
      const struct mf_bo *bo = &reference_table.buffers[i];
      const struct pectin_content content = {bo->handle, bo->offset, reference_table.generations[i]};
      pectin_synced_record(&expected, content, bo->no_sync, 3);
   }
   pectin_record_sources(&sources, &actual, 3);
   assert(expected.next == actual.next);
   assert(!memcmp(expected.entries, actual.entries, sizeof(actual.entries)));
}

static void
check_snapshots(void)
{
   uint8_t addresses[64];
   for (int fmt = 0; fmt <= MFWS_FMT_X420; ++fmt) {
      struct upload_ent original[32];
      struct pectin_snapshot table[32];
      struct mfws_surface s = {
         .width = 33, .height = 7, .pitch = 768, .alpha_pitch = 128,
         .c_width = 17, .c_height = 4, .cpu = addresses, .alpha_cpu = addresses + 1,
      };
      const struct pectin_source key = upload_source(&s, fmt);
      assert(pectin_find_upload(NULL, 0, &key) == UINT32_MAX);
      for (unsigned i = 0; i < 32; ++i) {
         struct mfws_surface next = s;
         struct mf_bo *bo = &buffers[i % 8];
         int format = fmt;
         switch (i % 12) {
         case 1: next.cpu = addresses + 2; break;
         case 2: next.width++; break;
         case 3: next.height++; break;
         case 4: next.pitch++; break;
         case 5: next.alpha_cpu = addresses + 3; break;
         case 6: next.c_width++; break;
         case 7: next.c_height++; break;
         case 8: next.alpha_pitch++; break;
         case 9: format = (fmt + 1) % 16; break;
         case 10: bo = NULL; break;
         }
         original[i] = snapshot(&next, format, bo, i, 0, 0, 0);
         table[i] = (struct pectin_snapshot){.source = upload_source(&next, format), .binding = {.bo = bo}};
         uint32_t expected = UINT32_MAX;
         for (unsigned j = i + 1; j; --j)
            if (same_source(&original[j - 1], &s, fmt)) {
               expected = j - 1;
               break;
            }
         assert(pectin_find_upload(table, i + 1, &key) == expected);
      }
   }
}

static void
check_staging(void)
{
   const uint32_t widths[] = {0, 1, 10240, 10241, 262144, 262145, 1 << 20, 10 << 20, (10 << 20) + 1,
                               64 << 20, (64 << 20) + 1, UINT32_MAX};
   for (int fmt = 0; fmt <= MFWS_FMT_X420; ++fmt) {
      for (unsigned i = 0; i < sizeof(widths) / sizeof(*widths); ++i) {
         const struct mfws_surface s = {.width = widths[i], .height = 1, .c_width = 127, .c_height = 1};
         uint32_t p = 0, a = 0, q = 0;
         const uint64_t need = upload_bytes_need(&s, fmt, &p, &a, &q);
         for (unsigned flags = 0; flags < 16; ++flags) {
            const bool occupied = flags & 1, pack = flags & 2;
            const uint32_t cap = flags & 4 ? 64 << 20 : 0;
            const struct pectin_usage usage = {.small = flags & 8 ? 10240 : 0, .large = flags & 8 ? 4096 : 0};
            const struct pectin_stage_plan stage = pectin_stage_plan(upload_image(&s, fmt), occupied);
            const struct pectin_storage storage = pectin_stage_storage(stage, usage, pack, cap);
            if (!need) {
               assert(stage.kind == PECTIN_STAGE_INVALID && !storage.pool);
               continue;
            }
            assert(stage.bytes == need && stage.pitch == p && stage.alpha_offset == a && stage.alpha_pitch == q);
            if (need > 10 << 20) {
               assert(stage.kind == (occupied ? PECTIN_STAGE_CONFLICT : PECTIN_STAGE_CACHE));
               assert(storage.pool == (occupied ? PECTIN_POOL_NONE : PECTIN_POOL_BIG));
               assert(storage.allocate == (occupied || cap >= need ? 0 : pectin_cache_capacity(need)));
            } else {
               const struct pectin_placement old = pectin_upload_placement(usage, need, pack);
               const unsigned pool = !old.valid ? PECTIN_POOL_NONE : old.compact ? PECTIN_POOL_COMPACT :
                                     old.large ? PECTIN_POOL_LARGE : PECTIN_POOL_SMALL;
               assert(stage.kind == PECTIN_STAGE_RING && storage.pool == pool);
               assert(!old.valid || storage.offset == old.offset);
            }
         }
      }
   }
}

static void
check_pool(void)
{
   struct pectin_large_pool pool = {0};
   struct mf_bo *slots[24] = {0};
   unsigned owners[8] = {0};
   for (unsigned step = 0; step < 512; ++step) {
      const unsigned i = step % 8, slot = step % 5 ? step % 24 : 1;
      const uint32_t wait = slots[owners[i]] == &buffers[i] ? owners[i] : UINT32_MAX;
      assert(pectin_large_wait(&pool) == wait && pool.next == i);
      if (wait != UINT32_MAX)
         slots[wait] = NULL;
      slots[slot] = pool.buffers[i] = &buffers[i];
      owners[i] = slot;
      pectin_bind_large(&pool, slot);
      assert(!memcmp(slots, pool.slots, sizeof(slots)));
   }
   for (unsigned i = 0; i <= 24; ++i) {
      bool readers[24] = {0};
      if (i < 24)
         readers[i] = true;
      for (unsigned flags = 0; flags < 4; ++flags) {
         const bool miss = flags & 1, active = flags & 2;
         assert(pectin_drain_cache(miss, active, readers) == (miss && (active || i < 24)));
      }
   }
}

static void
check_streams(void)
{
   struct mf_bo *bos[64];
   const struct pectin_stream_buffers streams = {&buffers[0], &buffers[1], &buffers[2]};
   for (unsigned mask = 0; mask < 8; ++mask) {
      for (unsigned count = 0; count <= 64; ++count) {
         for (unsigned i = 0; i < count; ++i)
            bos[i] = i < 3 && (mask & (1 << i)) ? &buffers[i] : &buffers[3];
         for (unsigned bits = 0; bits < 4; ++bits) {
            const struct pectin_usage used = {.vertex = bits & 1 ? 2048 : 0, .params = bits & 2 ? 4096 : 0};
            struct mf_bo *vb = used.vertex ? streams.vertex : streams.compact;
            struct mf_bo *ub = used.params ? streams.params : streams.compact;
            assert(pectin_draw_fits(count ? bos : NULL, count, used, 120, 1024, streams) ==
                   reference_fits(bos, count, vb, ub));
         }
      }
   }
}

int
main(void)
{
   check_targets();
   check_foreign();
   check_snapshots();
   check_staging();
   check_pool();
   check_streams();
   puts("PASS compositor surface storage, snapshots, cache reuse and stream limits");
   return 0;
}
