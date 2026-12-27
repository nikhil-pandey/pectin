/* Run the original dispatch planner and submit loop against the Rust archive.
 * Retain only the fields of the native pipeline and command that they access. */
#include "graphics/compiler/mfcs_dispatch.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

#define V3D_MAX_WG 256u
#define MFCS_MAX_COARSEN_WG 1024u
#define CS_SLICE_US 20000.0f

struct variant_key {
   uint32_t local[3], whole[3];
   uint8_t bounded, coarsened;
};
struct mf_compute_pipeline {
   uint32_t local_size[3];
};
struct variant {
   struct variant_key key;
   struct mf_compute_pipeline cp;
   float us_per_wg, peak_us;
   bool uneven;
};
struct mfcs_pipeline {
   bool retile_ok, coarsen_ok, has_barrier;
   struct variant variants[8];
   unsigned count;
};
struct mf_compute_dispatch {
   const struct mf_compute_pipeline *pipeline;
   uint32_t base_x, base_y, base_z, wg_x, wg_y, wg_z;
   bool not_first, not_last;
};

static struct variant *
get_variant(struct mfcs_pipeline *p, const struct variant_key *key, char *err, size_t err_size)
{
   (void)err;
   (void)err_size;
   assert(p->count < 8);
   struct variant *v = &p->variants[p->count++];
   v->key = *key;
   return v;
}

static struct {
   struct pectin_cs_slice slices[4096];
   unsigned count, fail_at;
} g_dev;

static bool
mf_compute_run(void *device, const struct mf_compute_dispatch *d)
{
   assert(device == &g_dev && g_dev.count < 4096);
   g_dev.slices[g_dev.count++] = (struct pectin_cs_slice){
      .base = { d->base_x, d->base_y, d->base_z }, .groups = { d->wg_x, d->wg_y, d->wg_z },
      .not_first = d->not_first, .not_last = d->not_last,
   };
   return g_dev.count != g_dev.fail_at;
}

static uint64_t
elapsed(unsigned index)
{
   static const uint64_t samples[] = { 0, 80, 81, 82, 187, 93, 212, 719 };
   return samples[index % 8];
}

static uint64_t
rp_last_job_us(void)
{
   return elapsed(g_dev.count - 1);
}

#include "reference.inc"

static unsigned plans, runs, submitted;

static void
compare_plan(struct mfcs_pipeline p, const uint32_t groups[3], const uint32_t threads[3], const uint32_t *grid)
{
   const struct pectin_cs_plan rust = pectin_cs_plan(cs_size(groups), cs_size(threads),
      grid ? cs_size(grid) : (struct pectin_cs_size){0}, grid != NULL, p.retile_ok, p.coarsen_ok, p.has_barrier);
   struct variant_key key = { .bounded = grid != NULL };
   bool ok = choose_local(&p, threads, key.local, &key.coarsened);
   ++plans;
   assert(ok == (rust.whole[0] != 0));
   if (!ok)
      return;
   memcpy(key.whole, key.local, sizeof(key.whole));
   assert(!memcmp(key.whole, rust.whole, sizeof(key.whole)));
   uint32_t wg[3];
   for (unsigned i = 0; i < 3; ++i) {
      wg[i] = groups[i] * (key.coarsened ? 1 : threads[i] / key.local[i]);
      assert(wg[i] == rust.groups[i]);
      assert(rust.grid[i] == (grid ? grid[i] : groups[i] * threads[i]));
   }
   struct cs_box boxes[8];
   unsigned count = cs_boxes(&p, &key, wg, grid, boxes, NULL, 0);
   assert(count == rust.count && p.count == count);
   for (unsigned i = 0; i < count; ++i) {
      const struct pectin_cs_box *box = &rust.boxes[i];
      const struct variant_key *k = &boxes[i].v->key;
      assert(!memcmp(boxes[i].groups, box->groups, sizeof(box->groups)));
      assert(!memcmp(boxes[i].first, box->first, sizeof(box->first)));
      assert(!memcmp(k->local, box->local, sizeof(box->local)));
      assert(k->coarsened == box->coarsened && k->bounded == box->bounded);
   }
}

static bool
submit(void *context, struct pectin_cs_slice slice, uint64_t *us)
{
   unsigned *index = context;
   assert(*index < g_dev.count);
   assert(!memcmp(&slice, &g_dev.slices[*index], sizeof(slice)));
   *us = elapsed(*index);
   ++*index;
   return *index != g_dev.fail_at;
}

static void
compare_run(const uint32_t groups[3], bool uneven, float estimate, float peak, unsigned fail_at)
{
   struct variant v = { .cp.local_size = { 16, 4, 4 }, .uneven = uneven, .us_per_wg = estimate, .peak_us = peak };
   struct cs_box box = { .first = { 2, 11, 7 }, .v = &v };
   memcpy(box.groups, groups, sizeof(box.groups));
   struct mf_compute_dispatch d = {0};
   g_dev.count = 0;
   g_dev.fail_at = fail_at;
   uint64_t us = 0;
   unsigned count = 0;
   bool ok = cs_run_sliced(&box, &d, &us, &count);

   struct pectin_cs_box region = {0};
   memcpy(region.groups, box.groups, sizeof(box.groups));
   memcpy(region.first, box.first, sizeof(box.first));
   unsigned index = 0;
   struct pectin_cs_result rust = pectin_cs_run(region, cs_size(v.cp.local_size), uneven, estimate, peak,
                                                submit, &index, cs_decay);
   assert(ok == rust.ok && us == rust.us && count == rust.slices && count == index);
   assert(v.us_per_wg == rust.us_per_wg && v.peak_us == rust.peak_us);
   ++runs;
   submitted += count;
}

int
main(void)
{
   static const uint32_t sizes[][3] = {
      {1, 1, 1}, {4, 4, 4}, {16, 8, 2}, {32, 16, 1}, {32, 32, 1}, {257, 1, 1},
      {1024, 1, 1}, {1025, 1, 1}, {33, 9, 5}, {5, 13, 3}, {8, 8, 16},
   };
   for (unsigned flags = 0; flags < 8; ++flags) {
      struct mfcs_pipeline p = { .retile_ok = flags & 1, .coarsen_ok = flags & 2, .has_barrier = flags & 4 };
      for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
         const uint32_t *threads = sizes[i];
         for (unsigned mask = 0; mask < 8; ++mask) {
            const uint32_t groups[3] = { mask & 1 ? 1 : 5, mask & 2 ? 1 : 7, mask & 4 ? 1 : 3 };
            compare_plan(p, groups, threads, NULL);
            for (unsigned partial = 0; partial < 8; ++partial) {
               uint32_t grid[3];
               for (unsigned axis = 0; axis < 3; ++axis)
                  grid[axis] = groups[axis] * threads[axis] - ((partial >> axis) & 1) * (threads[axis] / 2);
               compare_plan(p, groups, threads, grid);
            }
         }
      }
   }

   static const uint32_t shapes[][3] = {
      {1, 1, 1}, {4, 1, 1}, {5, 1, 1}, {13, 7, 3}, {31, 33, 1}, {16, 16, 4}, {41, 5, 5},
   };
   static const float costs[][2] = { {0, 0}, {0.25f, 0.25f}, {13.1f, 512}, {312.7f, 200001}, {30000, 40000} };
   for (unsigned i = 0; i < sizeof(shapes) / sizeof(shapes[0]); ++i)
      for (unsigned j = 0; j < sizeof(costs) / sizeof(costs[0]); ++j)
         for (unsigned uneven = 0; uneven < 2; ++uneven)
            for (unsigned fail = 0; fail < 4; ++fail)
               compare_run(shapes[i], uneven, costs[j][0], costs[j][1], fail);

   /* Exercise each 16-bit axis limit and the cap on workgroups per submission. */
   compare_run((uint32_t[]){ 65536, 2, 1 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 1, 65536, 2 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 1, 1, 65536 }, false, 0.001f, 0, 0);
   compare_run((uint32_t[]){ 4096, 1024, 3 }, false, 0.001f, 0, 0);
   printf("PASS %u dispatch plans, %u runs, %u slices\n", plans, runs, submitted);
}
