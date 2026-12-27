/* Picture hash and receipt ownership from mfws.c, with job storage omitted. */
static uint64_t
hash_bytes(uint64_t h, const void *data, size_t n)
{
   const uint8_t *p = data;
   while (n) {
      uint64_t w = 0;
      const size_t take = n < 8 ? n : 8;
      memcpy(&w, p, take);
      const unsigned __int128 m = (unsigned __int128)(h ^ w ^ 0x9e3779b97f4a7c15u) * 0xd6e8feb86659fd93u;
      h = (uint64_t)m ^ (uint64_t)(m >> 64) ^ (h << 23 | h >> 41);
      p += take;
      n -= take;
   }
   return h ? h : 1;
}

static bool
reference_picture(struct drawn history[256], const struct pectin_recording *job, const float color[4])
{
   const struct pectin_target_key *t = &job->target;
   const uint32_t shape[] = {
      t->va, t->offset, t->width, t->height, t->pitch, (uint32_t)t->format,
      t->alpha_offset, t->alpha_pitch, job->progress.draws,
   };
   uint64_t h = hash_bytes(job->hash, shape, sizeof(shape));
   h = hash_bytes(h, color, sizeof(float[4]));
   struct drawn *prev = &history[t->handle % 256];
   const bool same = prev->handle == t->handle && prev->hash == h && prev->gen == job->before;
   *prev = (struct drawn){t->handle, h, job->after};
   return same;
}

static void
reference_lost(struct pectin_recording *job, int *parked)
{
   if (job->parts) {
      for (uint32_t i = 0; i < job->parts; ++i)
         __atomic_store_n(job->receipts[i], MF_PART_FAILED, __ATOMIC_RELEASE);
      job->parts = 0;
      job->active = false;
      if (parked)
         *parked = -1;
   }
}
