#include "batch.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

struct mf_bo { uint32_t handle, offset; bool no_sync; };
static struct {
   bool active, draws, upload_lg_used;
   struct { bool failed, color1_store, has_copy; } job;
   struct mf_bo dst_bo, foreign[40];
   uint64_t foreign_gen[40];
   uint32_t nforeign;
} g_batch;
static struct { bool active; } g_parked;
static struct { bool used_in_batch; } g_big_cache;
static unsigned calls;

static bool batch_reads(const void *job, struct mfws_ref dst)
{
   ++calls;
   return *(const bool *)job && dst.handle;
}

static bool area_untouched(const void *job, const void *area)
{
   calls += 2;
   return job && area && *(const bool *)area;
}

#include "batch_reference.inc"

static void check_dependencies(void)
{
   const struct mfws_ref values[] = {{0,0}, {1,0}, {1,2}, {3,2}, {4,0}, {5,6}};
   for (unsigned i = 0; i < 6; ++i) {
      for (unsigned j = 0; j < 6; ++j) {
         struct mfws_ref target = values[i], dst = values[j];
         assert(pectin_same_memory(target, dst) == same_memory(target, dst));
         for (unsigned k = 0; k < 216; ++k) {
            const struct mfws_ref reads[] = {values[k % 6], values[k / 6 % 6], values[k / 36]};
            for (unsigned mode = 0; mode < 16; ++mode) {
               unsigned count = mode & 3;
               const bool hazard = mode & 4, untouched = mode & 8;
               calls = 0;
               bool expected = reference_pass(target, 4, dst, reads, count, &hazard, &untouched);
               unsigned queries = calls;
               calls = 0;
               assert(pectin_lets_pass(target, 4, dst, count ? reads : NULL, count, &hazard,
                                       untouched ? &untouched : NULL, batch_reads, area_untouched) == expected);
               assert(calls == queries);
            }
         }
      }
   }
}

static void check_parking(void)
{
   const uint64_t sizes[] = {0, 524287, 524288, 524289, UINT64_MAX};
   for (unsigned i = 0; i < 256; ++i) {
      g_parked.active = i & 1;
      g_batch.active = i & 2;
      g_batch.draws = i & 4;
      g_batch.job.failed = i & 8;
      g_batch.job.color1_store = i & 16;
      g_batch.job.has_copy = i & 32;
      g_big_cache.used_in_batch = i & 64;
      g_batch.upload_lg_used = i & 128;
      struct pectin_batch state = {g_parked.active, g_batch.active, g_batch.draws, g_batch.job.failed,
                                   g_batch.job.color1_store, g_batch.job.has_copy, g_big_cache.used_in_batch,
                                   g_batch.upload_lg_used};
      for (unsigned j = 0; j < 5; ++j) {
         uint64_t mine = sizes[j];
         for (unsigned delta = 0; delta < 2; ++delta) {
            uint64_t pixels = mine / 4 + delta;
            assert(pectin_can_park(state, mine, pixels) == reference_park(mine, pixels));
         }
      }
   }
}

static void check_history(void)
{
   struct pectin_history history = {0};
   g_batch.nforeign = 40;
   g_batch.dst_bo.handle = 7;
   for (unsigned round = 0; round < 128; ++round) {
      for (unsigned i = 0; i < 40; ++i) {
         unsigned handle = (round * 11 + i) % 95;
         struct mf_bo *b = &g_batch.foreign[i];
         *b = (struct mf_bo){handle, 16 * (handle + round / 8), i % 13 == 0};
         uint64_t gen = g_batch.foreign_gen[i] = i % 11 ? round + 1 : 0;
         pectin_synced_record(&history, (struct pectin_content){handle, b->offset, gen}, b->no_sync,
                              g_batch.dst_bo.handle);
      }
      synced_record_locked();
      assert(history.next == g_synced_next);
      assert(!memcmp(history.entries, g_synced, sizeof g_synced));
      for (unsigned i = 0; i < 95; ++i) {
         struct mfws_surface s = {.handle = i, .va = 16 * (i + round / 8), .gen = round + 1};
         assert(pectin_synced_at(&history, (struct pectin_content){s.handle, s.va, s.gen}) == synced_at(&s));
      }
   }
}

int main(void)
{
   check_dependencies();
   check_parking();
   check_history();
   puts("PASS compositor batch dependencies, parking and sync history");
}
