/* Compare decisions and removal order with the original locked helpers.
 * The compiler's mip_cache workload exercises GPU allocation and transfer adapters. */
#include "graphics/compiler/mfcs.h"
#include "graphics/compiler/mfcs_shadow.h"
#include "mfv3d.h"
#include <assert.h>
#include <string.h>

static struct mf_device g_dev;
static struct mf_bo *destroyed[RP_BO_POOL_MAX];
static unsigned ndestroyed;

struct mf_bo *
mf_bo_create_ex(struct mf_device *dev, uint32_t bytes, const char *tag, bool mapped)
{
   assert(dev == &g_dev);
   return NULL; /* a pool miss */
}

void
mf_bo_destroy(struct mf_device *dev, struct mf_bo *bo)
{
   assert(dev == &g_dev && ndestroyed < RP_BO_POOL_MAX);
   destroyed[ndestroyed++] = bo;
}

#include "reference.inc"

static struct pectin_shadow_removals removed;
static unsigned pool_cases, cache_cases, view_cases, store_cases;

static void
shadow_cache_remove_at_locked(uint32_t idx)
{
   assert(idx < g_shadow_cache_n && removed.count < RP_SHADOW_CACHE_MAX);
   removed.index[removed.count++] = idx;
   g_shadow_cache_bytes -= g_shadow_cache[idx]->dst.bo->size;
   for (uint32_t i = idx + 1; i < g_shadow_cache_n; i++)
      g_shadow_cache[i - 1] = g_shadow_cache[i];
   g_shadow_cache[--g_shadow_cache_n] = NULL;
}

static void
compare_pool(void)
{
   static const uint32_t sizes[] = {
      4096, 8192, 128 << 10, (128 << 10) + 1, 256 << 10, (256 << 10) + 1, 2 << 20,
      16 << 20, 32 << 20, (32 << 20) + 1, 1u << 31, UINT32_MAX,
   };
   struct mf_bo buffers[RP_BO_POOL_MAX];
   for (unsigned count = 0; count <= RP_BO_POOL_MAX; count++) {
      for (unsigned pattern = 0; pattern < 8; pattern++) {
         struct pectin_bo_pool pool = { .count = count };
         uint64_t used = 0;
         for (unsigned i = 0; i < count; i++) {
            pool.size[i] = pattern == 0 ? 4096 : sizes[(i + pattern) % 7];
            if (pattern == 7 && i < 2)
               pool.size[i] = 16 << 20;
            bool mapped = (i + pattern) % 3 == 0;
            pool.mapped |= (uint32_t)mapped << i;
            buffers[i] = (struct mf_bo){ .size = pool.size[i], .map = mapped ? &g_dev : NULL };
            used += pool.size[i];
         }
         for (unsigned k = 0; k < sizeof(sizes) / sizeof(sizes[0]); k++) {
            for (unsigned action = 0; action < 3; action++) {
               ++pool_cases;
               g_rp_bo_pool_bytes = used;
               g_rp_bo_pool_n = count;
               for (unsigned i = 0; i < count; i++)
                  g_rp_bo_pool[i] = &buffers[i];
               if (action < 2) {
                  struct mf_bo *bo = rp_bo_take_locked(sizes[k], action, "test");
                  assert(pectin_bo_take(&pool, sizes[k], action) == (bo ? (uint32_t)(bo - buffers) : UINT32_MAX));
               } else {
                  struct mf_bo bo = { .size = sizes[k] };
                  ndestroyed = 0;
                  rp_bo_give_locked(&bo);
                  uint32_t evict = pectin_bo_give(&pool, sizes[k]);
                  if (ndestroyed && destroyed[0] == &bo) {
                     assert(evict == UINT32_MAX);
                  } else {
                     assert(ndestroyed == evict && g_rp_bo_pool_n == count - evict + 1);
                     for (unsigned i = 0; i < evict; i++)
                        assert(destroyed[i] == &buffers[i]);
                  }
               }
            }
         }
      }
   }
}

static void
compare_cache(unsigned count, unsigned pattern, uint32_t need, bool invalidate)
{
   struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX] = {0};
   struct shadow_cache_ent entries[RP_SHADOW_CACHE_MAX] = {0};
   struct mf_bo buffers[RP_SHADOW_CACHE_MAX] = {0};
   g_shadow_cache_n = count;
   g_shadow_cache_bytes = 0;
   removed.count = 0;
   uint32_t handle = pattern % 6, sid = pattern % 5, offset = pattern % 3;
   for (unsigned i = 0; i < count; i++) {
      struct shadow_cache_ent *e = g_shadow_cache[i] = &entries[i];
      e->handle = 1 + i % 4;
      e->surface_id = i % 7;
      e->offset = i % 3;
      e->lru_tick = pattern == 0 ? UINT64_MAX : (i * 7 + pattern) % 19;
      e->pins = pattern == 1 || (i + pattern) % 4 == 0;
      e->dst.bo = &buffers[i];
      e->dst.bo->size = (1 + i % 3) << 20;
      g_shadow_cache_bytes += e->dst.bo->size;
      slots[i] = (struct pectin_shadow_slot){ e->lru_tick, e->handle, e->offset, e->surface_id,
                                             e->dst.bo->size, e->pins };
   }
   struct pectin_shadow_removals plan;
   if (invalidate) {
      shadow_cache_invalidate_locked(handle, sid);
      plan = pectin_shadow_invalidate(slots, count, handle, sid);
   } else {
      shadow_cache_evict_for_locked(need, handle, offset);
      plan = pectin_shadow_evict(slots, count, need, handle, offset);
   }
   assert(plan.count == removed.count && !memcmp(plan.index, removed.index, removed.count));
   assert(pectin_shadow_fits(g_shadow_cache_n, g_shadow_cache_bytes, need) ==
          (g_shadow_cache_n < RP_SHADOW_CACHE_MAX && g_shadow_cache_bytes + need <= RP_SHADOW_CACHE_MAX_BYTES));
   ++cache_cases;
}

static void
compare_views(unsigned levels, unsigned level, unsigned variant)
{
   struct mf_bo bo = { .handle = 42 };
   struct mf_surface rt = { .bo = &bo, .format = MF_FORMAT_RGBA8_UNORM, .tiling = MF_TILING_RASTER };
   struct mfcs_texture root = { .handle = bo.handle, .gen = 9, .width = 16384, .height = 16384, .levels = levels };
   struct shadow_cache_ent entry = {
      .handle = root.handle, .gen = root.gen, .width = root.width, .height = root.height,
      .format = rt.format, .levels = levels, .dst.bo = &bo, .valid = true,
   };
   struct pectin_shadow_key cached = {
      .gen = entry.gen, .handle = entry.handle, .width = entry.width, .height = entry.height,
      .format = entry.format, .levels = levels,
   };
   struct pectin_mip_store store = { .next_gen = root.gen + 1 };
   for (unsigned i = 0; i < levels; i++) {
      store.level_width[i] = entry.mt.slice[i].width = root.width >> i;
      store.level_height[i] = entry.mt.slice[i].height = root.height >> i;
      cached.level_offset[i] = entry.level_offset[i] = root.level_offset[i] = 4096 + i * 8192;
      cached.level_pitch[i] = entry.level_pitch[i] = root.level_pitch[i] = 65536 >> i;
   }
   rt.width = store.level_width[level];
   rt.height = store.level_height[level];
   rt.offset = entry.level_offset[level];
   rt.stride = entry.level_pitch[level];
   switch (variant) {
   case 0: break;
   case 1: root.levels = 1; break;
   case 2: root.levels = MFCS_MAX_LEVELS + 1; break;
   case 3: root.handle++; break;
   case 4: root.width++; break;
   case 5: root.height++; break;
   case 6: root.level_offset[level]++; break;
   case 7: root.level_pitch[level]++; break;
   case 8: root.gen = 0; break;
   case 9: root.gen++; break;
   case 10: store.next_gen = 0; break;
   case 11: store.next_gen = root.gen; break;
   case 12: root.layers = 1; break;
   case 13: root.layers = 2; break;
   case 14: root.kind = MFCS_TEX_2D_ARRAY; break;
   case 15: rt.format = MF_FORMAT_BGRA8_UNORM; break;
   case 16: rt.tiling = MF_TILING_UIF_XOR; break;
   case 17: rt.offset++; break;
   case 18: rt.stride++; break;
   case 19: rt.width++; break;
   case 20: rt.height++; break;
   }
   root.offset = root.level_offset[0];
   root.pitch = root.level_pitch[0];
   entry.offset = entry.level_offset[0];
   entry.pitch = entry.level_pitch[0];
   struct pectin_shadow_key view = {
      .gen = root.gen, .handle = root.handle, .width = root.width, .height = root.height,
      .format = rt.format, .levels = root.levels,
   };
   memcpy(view.level_offset, root.level_offset, sizeof(view.level_offset));
   memcpy(view.level_pitch, root.level_pitch, sizeof(view.level_pitch));
   const struct pectin_shadow_key key = pectin_shadow_key(&root, rt.format);
   assert(key.gen == view.gen && key.handle == view.handle && key.width == view.width && key.height == view.height);
   assert(key.format == view.format && key.levels == view.levels);
   for (unsigned i = 0; i < MFCS_MAX_LEVELS; ++i) {
      bool used = !i || (root.levels <= MFCS_MAX_LEVELS && i < root.levels);
      assert(key.level_offset[i] == (used ? view.level_offset[i] : 0));
      assert(key.level_pitch[i] == (used ? view.level_pitch[i] : 0));
   }
   const uint32_t masks[] = { 0, 1, 1u << level, (1u << levels) - 1 };
   for (unsigned i = 0; i < sizeof(masks) / sizeof(masks[0]); i++) {
      entry.dirty_levels = masks[i];
      uint32_t dirty = shadow_dirty_for_view(&entry, root.levels);
      assert(pectin_shadow_dirty(entry.dirty_levels, root.levels) == dirty);
      for (unsigned pins = 0; pins <= 1; pins++) {
         bool hit = root.gen && shadow_cache_matches(&entry, &root, rt.format, root.levels) && !(dirty && pins);
         assert(pectin_shadow_lookup(&cached, &view, entry.dirty_levels, pins) == (hit ? dirty : UINT32_MAX));
         for (unsigned render = 0; render <= 1; ++render) {
            struct pectin_shadow_acquisition plan =
               pectin_shadow_acquire(root.levels, hit ? dirty : UINT32_MAX, render);
            unsigned layout = root.levels > MFCS_MAX_LEVELS ? PECTIN_SHADOW_INVALID :
                              root.levels > 1 ? PECTIN_SHADOW_CHAIN : PECTIN_SHADOW_SINGLE;
            assert(plan.layout == (hit ? PECTIN_SHADOW_CACHED : layout));
            assert(plan.copy_now == (render ? 0 : hit ? dirty : UINT32_MAX));
            assert(plan.deferred == (render && (!hit || dirty)));
            assert(plan.hit == (hit && (!render || !dirty)));
         }
         ++view_cases;
      }
   }
   entry.dirty_levels = 0;
   store.offset = rt.offset;
   store.stride = rt.stride;
   store.width = rt.width;
   store.height = rt.height;
   store.layers = root.layers;
   store.is_2d = root.kind == MFCS_TEX_2D;
   store.raster = rt.tiling == MF_TILING_RASTER;
   g_shadow_cache_n = 1;
   g_shadow_cache[0] = &entry;
   removed.count = 0;
   shadow_cache_store_mip_locked(&rt, &root, store.next_gen);
   uint32_t changed = pectin_shadow_store(&cached, &view, &store);
   assert(changed == entry.dirty_levels && removed.count == !changed);
   if (changed)
      assert(entry.gen == store.next_gen);
   ++store_cases;
}

static void
compare_transfers(void)
{
   for (unsigned flags = 0; flags < 8; ++flags) {
      const bool queue = flags & 1, destination_clean = flags & 2, source_clean = flags & 4;
      const struct pectin_copy_mode mode = pectin_shadow_mode(queue, destination_clean, source_clean);
      assert(mode.queued == (queue && destination_clean));
      assert(mode.wait == (!mode.queued || !source_clean));
   }
   for (unsigned levels = 1; levels <= MFCS_MAX_LEVELS; ++levels) {
      for (unsigned mask = 0; mask < (1u << levels); ++mask) {
         for (unsigned clean = 0; clean < 2; ++clean) {
            const struct pectin_shadow_transfers plan = pectin_shadow_transfers(levels, mask, clean);
            assert(plan.chain == (levels > 1));
            assert(plan.sync == (levels > 1 && !clean));
            unsigned count = 0;
            for (unsigned level = 0; level < levels; ++level)
               if (levels == 1 || (mask & (1u << level))) {
                  assert(plan.levels[count] == level);
                  count++;
               }
            assert(plan.count == count);
         }
      }
   }
}

/* Compare the three in-job searches at 70faa14. The estimate ignores
 * format and counts every missing unit independently. */
static void
compare_job_views(void)
{
   struct pectin_job_view copies[32], units[32];
   unsigned cases = 0;
   for (unsigned count = 0; count <= 32; ++count) {
      for (unsigned i = 0; i < count; ++i)
         copies[i] = (struct pectin_job_view){1 + i % 8, 64, 512, 128, 64, 2, 1};
      for (unsigned flags = 0; flags < 256; ++flags) {
         unsigned missing = 0;
         for (unsigned u = 0; u < 24; ++u) {
            const struct pectin_job_view view = {
               .handle = 1 + u % 10, .offset = 64 + (flags & 1), .pitch = 512 + (flags & 2),
               .width = 128 + (flags & 4), .height = 64 + (flags & 8),
               .format = 2 + (flags & 16), .levels = flags >> 5,
            };
            units[u] = view;
            unsigned hit = UINT32_MAX;
            bool have = false;
            for (unsigned i = 0; i < count; ++i) {
               const struct pectin_job_view *sh = &copies[i];
               if (sh->handle == view.handle && sh->offset == view.offset && sh->pitch == view.pitch &&
                   sh->width == view.width && sh->height == view.height &&
                   sh->levels == (view.levels > 1 ? view.levels : 1)) {
                  have = true;
                  if (sh->format == view.format) {
                     hit = i;
                     break;
                  }
               }
            }
            missing += !have;
            assert(pectin_job_lookup(copies, count, view) == hit);
            ++cases;
         }
         assert(pectin_job_budget(copies, count, units, 24) == missing);
      }
   }
   printf("PASS %u in-job texture lookups and %u capacity estimates\n", cases, cases / 24);
}

int
main(void)
{
   compare_job_views();
   compare_transfers();
   compare_pool();
   const uint32_t needs[] = { 0, 1 << 20, 32 << 20, 64 << 20, (64 << 20) + 1, UINT32_MAX };
   for (unsigned k = 0; k < sizeof(needs) / sizeof(needs[0]); k++) {
      assert(!pectin_shadow_cacheable(0, needs[k]));
      assert(pectin_shadow_cacheable(1, needs[k]) == (needs[k] <= RP_SHADOW_CACHE_MAX_BYTES / 2));
      for (unsigned count = 0; count <= RP_SHADOW_CACHE_MAX; count++)
         for (unsigned pattern = 0; pattern < 32; pattern++)
            compare_cache(count, pattern, needs[k], k == 0);
   }
   for (unsigned levels = 1; levels <= MFCS_MAX_LEVELS; levels++)
      for (unsigned level = 0; level < levels; level++)
         for (unsigned variant = 0; variant <= 20; variant++)
            compare_views(levels, level, variant);
   printf("PASS %u buffer pool decisions, %u eviction and invalidation plans, %u lookups, %u mip stores\n",
          pool_cases, cache_cases, view_cases, store_cases);
   return 0;
}
