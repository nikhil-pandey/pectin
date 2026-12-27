/* Original graphics/compiler/mfcs.c pool and cache policy at b9d1b4a.
 * The test records removals in place of returning or freeing a GPU allocation. */
#define RP_BO_POOL_MAX_BYTES (64u * 1024u * 1024u)
static struct mf_bo *g_rp_bo_pool[RP_BO_POOL_MAX];
static uint32_t g_rp_bo_pool_n = 0;
static uint64_t g_rp_bo_pool_bytes = 0;

static struct mf_bo *
rp_bo_take_locked(uint32_t size, bool need_map, const char *tag)
{
   uint32_t best = RP_BO_POOL_MAX;
   uint32_t best_sz = ~0u;
   for (uint32_t i = 0; i < g_rp_bo_pool_n; i++) {
      struct mf_bo *b = g_rp_bo_pool[i];
      if (!b || b->size < size)
         continue;
      /* Keep GPU-only buffers unmapped so the kernel can skip cache maintenance. */
      if ((b->map != NULL) != need_map)
         continue;
      /* Accept exact match or up to 2x requested size to avoid memory bloat */
      if (b->size > size * 2u && b->size > 256u * 1024u)
         continue;
      if (b->size < best_sz) {
         best_sz = b->size;
         best = i;
         if (b->size == size)
            break;
      }
   }
   if (best < g_rp_bo_pool_n) {
      struct mf_bo *b = g_rp_bo_pool[best];
      g_rp_bo_pool_bytes -= b->size;
      for (uint32_t i = best + 1u; i < g_rp_bo_pool_n; i++)
         g_rp_bo_pool[i - 1u] = g_rp_bo_pool[i];
      g_rp_bo_pool[--g_rp_bo_pool_n] = NULL;
      b->upload_bytes = 0;
      return b;
   }
   return mf_bo_create_ex(&g_dev, size, tag, need_map);
}

static void
rp_bo_give_locked(struct mf_bo *bo)
{
   if (!bo)
      return;
   if (bo->size > RP_BO_POOL_MAX_BYTES / 2u) {
      mf_bo_destroy(&g_dev, bo);
      return;
   }
   while (g_rp_bo_pool_n >= RP_BO_POOL_MAX ||
          (g_rp_bo_pool_n > 0 && g_rp_bo_pool_bytes + bo->size > RP_BO_POOL_MAX_BYTES)) {
      struct mf_bo *ev = g_rp_bo_pool[0];
      g_rp_bo_pool_bytes -= ev->size;
      for (uint32_t i = 1u; i < g_rp_bo_pool_n; i++)
         g_rp_bo_pool[i - 1u] = g_rp_bo_pool[i];
      g_rp_bo_pool[--g_rp_bo_pool_n] = NULL;
      mf_bo_destroy(&g_dev, ev);
   }
   g_rp_bo_pool[g_rp_bo_pool_n++] = bo;
   g_rp_bo_pool_bytes += bo->size;
}

#define RP_SHADOW_CACHE_MAX_BYTES (128u * 1024u * 1024u)

struct shadow_cache_ent {
   uint32_t handle, offset, width, height, pitch, surface_id;
   enum mf_format format;
   uint32_t levels;
   uint32_t level_offset[MFCS_MAX_LEVELS], level_pitch[MFCS_MAX_LEVELS];
   uint64_t gen;
   struct mf_miptree mt;
   struct mf_surface dst;
   uint32_t dirty_levels; /* valid layout, these images need a TFU refresh before sampling */
   bool valid;
   bool evicted;
   uint32_t pins;
   uint64_t lru_tick;
};

static struct shadow_cache_ent *g_shadow_cache[RP_SHADOW_CACHE_MAX];
static uint32_t g_shadow_cache_n = 0;
static uint64_t g_shadow_cache_bytes = 0;

static void shadow_cache_remove_at_locked(uint32_t idx);

static void
shadow_cache_invalidate_locked(uint32_t handle, uint32_t sid)
{
   if (!handle && !sid)
      return;
   for (uint32_t i = 0; i < g_shadow_cache_n; ) {
      if (g_shadow_cache[i]->handle == handle || (sid && g_shadow_cache[i]->surface_id == sid))
         shadow_cache_remove_at_locked(i);
      else
         i++;
   }
}

static bool
shadow_cache_matches(const struct shadow_cache_ent *ent, const struct mfcs_texture *bt, enum mf_format mf,
                     uint32_t lvls)
{
   if (ent->handle != bt->handle || ent->offset != bt->offset || ent->width != bt->width ||
       ent->height != bt->height || ent->pitch != bt->pitch || ent->format != mf ||
       (lvls != 1 && ent->levels != lvls) || ent->gen != bt->gen)
      return false;
   for (uint32_t l = 1; l < lvls; l++)
      if (ent->level_offset[l] != bt->level_offset[l] || ent->level_pitch[l] != bt->level_pitch[l])
         return false;
   return true;
}

/* A base-only binding can share the level-zero address of a complete
 * tiled chain. Restrict its advertised LOD and refresh only that image.
 * A full-chain reader still needs every layout field to agree. */
static uint32_t
shadow_dirty_for_view(const struct shadow_cache_ent *ent, uint32_t levels)
{
   return levels == 1 ? ent->dirty_levels & 1u : ent->dirty_levels;
}

/* A private raster mip chain can be sampled and then updated one image at
 * a time. Keep only the exact old layout. Never reuse a view, a different
 * generation, or an entry whose transfer did not complete. */
static void
shadow_cache_store_mip_locked(const struct mf_surface *rt, const struct mfcs_texture *root, uint64_t next_gen)
{
   for (uint32_t i = 0; i < g_shadow_cache_n; ) {
      struct shadow_cache_ent *e = g_shadow_cache[i];
      if (e->handle != rt->bo->handle) {
         i++;
         continue;
      }
      uint32_t changed = 0;
      if (root && root->gen && next_gen && root->gen != next_gen && e->valid &&
          root->kind == MFCS_TEX_2D && root->layers <= 1 && root->levels > 1 &&
          root->levels <= MFCS_MAX_LEVELS && rt->tiling == MF_TILING_RASTER &&
          shadow_cache_matches(e, root, rt->format, root->levels)) {
         for (uint32_t l = 0; l < e->levels; ++l)
            if (e->level_offset[l] == rt->offset && e->level_pitch[l] == rt->stride &&
                e->mt.slice[l].width == rt->width && e->mt.slice[l].height == rt->height)
               changed |= 1u << l;
      }
      if (!changed) {
         shadow_cache_remove_at_locked(i);
         continue;
      }
      e->dirty_levels |= changed;
      e->gen = next_gen;
      i++;
   }
}

static void
shadow_cache_evict_for_locked(uint32_t need_bytes, uint32_t handle, uint32_t offset)
{
   /* First drop any unpinned stale entry for the exact same (handle, offset). */
   for (uint32_t i = 0; i < g_shadow_cache_n; ) {
      struct shadow_cache_ent *e = g_shadow_cache[i];
      if (e->pins == 0 && e->handle == handle && e->offset == offset)
         shadow_cache_remove_at_locked(i);
      else
         i++;
   }
   while (g_shadow_cache_n >= RP_SHADOW_CACHE_MAX ||
          (g_shadow_cache_n > 0 && g_shadow_cache_bytes + need_bytes > RP_SHADOW_CACHE_MAX_BYTES)) {
      uint32_t victim = RP_SHADOW_CACHE_MAX;
      uint64_t best_lru = ~0ull;
      for (uint32_t i = 0; i < g_shadow_cache_n; i++) {
         if (g_shadow_cache[i]->pins == 0 && g_shadow_cache[i]->lru_tick < best_lru) {
            best_lru = g_shadow_cache[i]->lru_tick;
            victim = i;
         }
      }
      if (victim >= g_shadow_cache_n)
         break;
      shadow_cache_remove_at_locked(victim);
   }
}
