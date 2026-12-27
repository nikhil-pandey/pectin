/* Original graphics/compiler/mfcs.c dispatch logic at 0ba96e3. */
/* Split or coarsen the Metal threadgroup to fit V3D's 256-thread hardware workgroup limit. */
static bool
choose_local(const struct mfcs_pipeline *p, const uint32_t tpg[3], uint32_t local[3], uint8_t *coarsened)
{
   const uint32_t total = tpg[0] * tpg[1] * tpg[2];
   *coarsened = 0;
   if (total <= V3D_MAX_WG) {
      for (int i = 0; i < 3; i++)
         local[i] = tpg[i];
      return true;
   }
   if (p->retile_ok) {
      uint32_t budget = V3D_MAX_WG;
      for (int i = 0; i < 3; i++) {
         uint32_t best = 1;
         for (uint32_t d = 1; d <= tpg[i] && d <= budget; d++)
            if (tpg[i] % d == 0)
               best = d;
         local[i] = best;
         budget /= best;
      }
      return true;
   }
   if (p->coarsen_ok && total <= MFCS_MAX_COARSEN_WG) {
      for (int i = 0; i < 3; i++)
         local[i] = tpg[i];
      *coarsened = 1;
      return true;
   }
   return false;
}

/* Groups of one size: 'groups' of them from 'first' on, run by variant v. */
struct cs_box {
   uint32_t first[3], groups[3];
   struct variant *v;
};

/* The boxes of a dispatch of wg workgroups; 0: a variant failed. It is one box, except where a grid of
 * threads cuts groups that have a barrier. V3D's barrier waits for every hardware thread of the group, and
 * one whose 16 threads are all past the grid would skip it behind guard_grid(): the others wait until the
 * GPU is reset. So these run without the guard: along each axis the whole groups, then the partial one at
 * its own size. All variants are compiled before the first box runs. Groups of more than 256 threads too,
 * with a barrier or without: coarsen_workgroup() does not leave out the threads past the grid. */
static unsigned
cs_boxes(struct mfcs_pipeline *p, const struct variant_key *key, const uint32_t wg[3], const uint32_t *grid,
         struct cs_box box[8], char *err, size_t err_size)
{
   const uint32_t *tpg = key->whole;
   if (!grid || !(p->has_barrier || key->coarsened) ||
       !(grid[0] % tpg[0] || grid[1] % tpg[1] || grid[2] % tpg[2])) {
      box[0] = (struct cs_box){ .groups = { wg[0], wg[1], wg[2] }, .v = get_variant(p, key, err, err_size) };
      return box[0].v ? 1 : 0;
   }
   unsigned n = 0;
   for (unsigned partial = 0; partial < 8; partial++) {   /* bit i: the last group along axis i */
      struct variant_key k = *key;
      struct cs_box *b = &box[n];
      bool empty = false;
      k.bounded = 0;
      for (unsigned i = 0; i < 3; i++) {
         const bool last = partial >> i & 1;
         b->first[i] = last ? grid[i] / tpg[i] : 0;
         b->groups[i] = last ? 1 : grid[i] / tpg[i];
         if (last)
            k.local[i] = grid[i] % tpg[i];
         empty |= !b->groups[i] || !k.local[i];
      }
      if (empty)
         continue;
      k.coarsened = k.local[0] * k.local[1] * k.local[2] > V3D_MAX_WG;
      b->v = get_variant(p, &k, err, err_size);
      if (!b->v)
         return 0;
      n++;
   }
   return n;
}

/* Split long dispatches to keep the shared compute queue responsive and avoid the
 * 500 ms GPU watchdog. For data-dependent loops, bound slice size using the peak
 * workgroup cost because an earlier slice may have done much less work. */
#define CS_SAFE_US 200000.0f
#define CS_UNEVEN_THREADS (256u * 1024u)
static bool
cs_run_sliced(const struct cs_box *box, struct mf_compute_dispatch *d, uint64_t *us, unsigned *slices)
{
   struct variant *v = box->v;
   const uint32_t nx = box->groups[0], ny = box->groups[1], nz = box->groups[2];
   const uint64_t all = (uint64_t)nx * ny * nz;
   d->pipeline = &v->cp;
   uint64_t done = 0, last = 0;
   float top = 0;   /* peak time per workgroup */
   while (done < all) {
      uint64_t want = v->us_per_wg > 0 ? (uint64_t)(CS_SLICE_US / v->us_per_wg) : all <= 4 ? all : (all + 63) / 64;
      if (last && want > last * 8)
         want = last * 8;
      if (v->uneven && all * d->pipeline->local_size[0] * d->pipeline->local_size[1] * d->pipeline->local_size[2] >= CS_UNEVEN_THREADS) {
         const uint64_t most = last ? (all + 7) / 8 : (all + 63) / 64;
         if (want > most)
            want = most;
      }
      if (v->uneven && v->peak_us > 0 && want > (uint64_t)(CS_SAFE_US / v->peak_us))
         want = (uint64_t)(CS_SAFE_US / v->peak_us);
      if (want < 1)
         want = 1;
      if (want > 1u << 22)
         want = 1u << 22;
      /* Each axis is limited to 65,535 groups. Split at row and layer boundaries. */
      const uint32_t x = (uint32_t)(done % nx), y = (uint32_t)(done / nx % ny), z = (uint32_t)(done / nx / ny);
      d->base_x = box->first[0] + x;
      d->base_y = box->first[1] + y;
      d->base_z = box->first[2] + z;
      d->wg_x = nx - x;
      d->wg_y = d->wg_z = 1;
      if (x || want < nx || nx > 65535) {
         if (want < d->wg_x)
            d->wg_x = (uint32_t)want;
         if (d->wg_x > 65535)
            d->wg_x = 65535;
      } else if (y || want < (uint64_t)nx * ny || ny > 65535) {
         d->wg_y = want / nx < ny - y ? (uint32_t)(want / nx) : ny - y;
         if (d->wg_y > 65535)
            d->wg_y = 65535;
      } else {
         const uint64_t layers = want / nx / ny;
         d->wg_y = ny;
         d->wg_z = layers < nz - z ? (uint32_t)layers : nz - z;
         if (d->wg_z > 65535)
            d->wg_z = 65535;
      }
      const uint64_t n = (uint64_t)d->wg_x * d->wg_y * d->wg_z;
      d->not_first = done != 0;
      d->not_last = done + n < all;
      ++*slices;
      if (!mf_compute_run(&g_dev, d)) {
         v->us_per_wg = v->us_per_wg > 0 ? v->us_per_wg * 8 : CS_SLICE_US;
         return false;
      }
      const uint64_t t = rp_last_job_us();
      const float per = (float)(t > 81 ? t - 80 : 1) / (float)n;   /* (submitting takes about 80 us) */
      /* Raise the cost estimate immediately, but lower it only after the entire dispatch. */
      if (per > v->us_per_wg)
         v->us_per_wg = per;
      if (per > top)
         top = per;
      if (per > v->peak_us)
         v->peak_us = per;
      *us += t;
      done += n;
      last = n;
   }
   if (top < v->us_per_wg)
      v->us_per_wg += (top - v->us_per_wg) * 0.1f;
   return true;
}
