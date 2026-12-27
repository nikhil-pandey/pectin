/* Test-only scheduling and sync decisions from mfws.c at 2bcf1b8.
 * Use test projections for the batch and controllable native job queries. */
static bool
same_memory(struct mfws_ref a, struct mfws_ref b)
{
   return a.handle == b.handle || (a.surface_id && a.surface_id == b.surface_id);
}

static bool
reference_pass(struct mfws_ref target, uint32_t twin, struct mfws_ref dst, const struct mfws_ref *reads,
               uint32_t nreads, const void *b, const void *area)
{
   if (!dst.handle || same_memory(dst, target) || dst.handle == twin || batch_reads(b, dst))
      return false;
   for (uint32_t i = 0; i < nreads; i++)
      if (same_memory(reads[i], target) && (i || !area_untouched(b, area)))
         return false;
   return true;
}

static bool
reference_park(uint64_t mine, uint64_t pixels)
{
   if (g_parked.active || !g_batch.active || !g_batch.draws || g_batch.job.failed || mine < 512 * 1024 ||
       pixels > mine / 4 || g_batch.job.color1_store || g_batch.job.has_copy || g_big_cache.used_in_batch ||
       g_batch.upload_lg_used)
      return false;
   return true;
}

#define SYNCED_MAX 64
static struct { uint32_t handle, va; uint64_t gen; } g_synced[SYNCED_MAX];
static uint32_t g_synced_next;

static bool
synced_at(const struct mfws_surface *s)
{
   if (!s->gen || !s->handle)
      return false;
   for (uint32_t i = 0; i < SYNCED_MAX; i++)
      if (g_synced[i].handle == s->handle && g_synced[i].va == s->va && g_synced[i].gen == s->gen)
         return true;
   return false;
}

static void
synced_record_locked(void)
{
   for (uint32_t i = 0; i < g_batch.nforeign; i++) {
      const struct mf_bo *b = &g_batch.foreign[i];
      const uint64_t gen = g_batch.foreign_gen[i];
      if (!gen || !b->handle || b->no_sync || b->handle == g_batch.dst_bo.handle)
         continue;
      uint32_t slot = SYNCED_MAX;
      for (uint32_t k = 0; k < SYNCED_MAX; k++)
         if (g_synced[k].handle == b->handle && g_synced[k].va == b->offset) {
            slot = k;
            break;
         }
      if (slot == SYNCED_MAX) {
         slot = g_synced_next;
         g_synced_next = (g_synced_next + 1) % SYNCED_MAX;
      }
      g_synced[slot].handle = b->handle;
      g_synced[slot].va = b->offset;
      g_synced[slot].gen = gen;
   }
}
