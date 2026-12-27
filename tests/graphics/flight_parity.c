#include "flight.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "flight_reference.inc"

static void
compare(const struct pectin_flights *got, const struct pectin_flights *ref)
{
   assert(!memcmp(&got->slots, &ref->slots, sizeof(got->slots)));
   assert(!memcmp(got->pending, ref->pending, sizeof(got->pending)));
   assert(!memcmp(got->cache_readers, ref->cache_readers, sizeof(got->cache_readers)));
   const int last = ref->slots.last;
   for (unsigned flags = 0; flags < 4; ++flags) {
      const bool dead = flags & 1, held = flags & 2;
      const uint64_t expected = !dead && !held && ref->pending[last] ? ref->jobs[last].sequence : 0;
      assert(pectin_latest_submission(got, dead, held) == expected);
   }
   for (int i = 0; i < 24; ++i) {
      const struct pectin_flight *a = &got->jobs[i], *b = &ref->jobs[i];
      assert(a->sequence == b->sequence && a->submitted == b->submitted && a->post == b->post);
      assert(a->user_sync == b->user_sync && a->sync_kib == b->sync_kib);
      assert(a->width == b->width && a->height == b->height && a->draws == b->draws && a->ops == b->ops);
      assert(a->textures == b->textures && a->texture_kib == b->texture_kib && a->upload_kib == b->upload_kib);
      assert(a->target.handle == b->target.handle && a->target.offset == b->target.offset);
      assert(a->target.size == b->target.size && a->target.no_post_sync == b->target.no_post_sync);
      assert(a->target.map == b->target.map && a->target.surface_id == b->target.surface_id);
      assert(!memcmp(a->target.name, b->target.name, sizeof(a->target.name)));
   }
}

static void
queue_cycle(int parked)
{
   struct pectin_flights got = {.slots = {.current = parked == 0, .parked = parked}};
   got.slots.next = got.slots.current + 1;
   if (got.slots.next == parked)
      got.slots.next++;
   struct pectin_flights ref = got;
   struct pectin_foreign sources = {0};
   for (unsigned i = 0; i < 40; ++i) {
      sources.buffers[i].handle = i + 1;
      sources.buffers[i].size = i % 5 ? 1023 * (i + 1) : UINT32_MAX;
   }
   static uint8_t memory[256];
   for (unsigned step = 0; step < 96; ++step) {
      const int slot = ref.slots.current;
      assert(slot != parked);
      assert(pectin_start_wait(&got, slot) == reference_start_wait(&ref, slot));
      assert(pectin_start_wait(&got, slot) == PECTIN_WAIT_IDLE);
      compare(&got, &ref);
      const struct mf_bo target = {
         .handle = step % 40 + 1, .offset = step * 4096, .size = 256, .map = memory,
         .no_post_sync = step & 1, .name = "flight", .surface_id = 100 + step,
      };
      sources.count = step % 41;
      const struct pectin_publication job = {
         .sequence = UINT64_C(0x100000000) + step, .submitted = 1000 * step,
         .sync_bytes = UINT64_C(0x40000000000) + 1023 * step,
         .draws = step + 1, .width = 1024 + step, .height = 768 - step, .ops = 1u << (step % 32),
         .small = 511, .large = step * 1024 + 513, .post = step & 2, .user_sync = step & 4, .big = step & 8,
      };
      assert(reference_publish(&ref, target, &sources, job) == slot);
      assert(pectin_publish_submission(&got, target, &sources, job) == slot);
      compare(&got, &ref);
      if (step % 7 == 0) {
         assert(pectin_start_wait(&got, slot) == reference_start_wait(&ref, slot));
         compare(&got, &ref);
      }
   }
   for (int i = 0; i < 24; ++i) {
      assert(pectin_start_wait(&got, i) == reference_start_wait(&ref, i));
      compare(&got, &ref);
   }
}

int main(void)
{
   for (int parked = -1; parked < 24; ++parked)
      queue_cycle(parked);
   struct pectin_timing times = {0};
   times = pectin_job_time(times, 1, 23, false);
   times = pectin_job_time(times, 95, 157, true);
   times = pectin_job_time(times, UINT64_MAX - 2, 1, false);
   assert(times.total == 88 && times.submission == 26 && times.wait == 62 && times.batches == 2);
   puts("PASS compositor flight publication, sequence lookup, completion and timing");
   return 0;
}
