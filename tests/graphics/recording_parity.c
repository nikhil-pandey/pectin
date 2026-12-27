#include "recording.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "recording_reference.inc"

static const struct pectin_target_key target = {259, 4096, 17, 512, 512, 2048, 3, 8192, 512};

static void
check_picture(void)
{
   struct drawn got[256] = {0}, expected[256] = {0};
   struct pectin_recording job = {0};
   for (unsigned i = 1; i < 120; ++i) {
      struct pectin_target_key dst = target;
      dst.handle += 256 * (i / 30);
      dst.alpha_offset += i / 10;
      pectin_begin_recording(&job, dst, 0, i);
      assert(job.active && job.hash == 1 && job.before == i && !job.after);
      assert(!job.progress.ops && !job.progress.draws);
      job.progress.draws = 100 + i / 5;
      pectin_record_write(&job, dst.handle + 1, i);
      assert(!job.after && !pectin_repeat_candidate(&job, true, false));
      pectin_record_write(&job, dst.handle, i + 1);
      assert(job.after == i + 1 && pectin_repeat_candidate(&job, true, false));
      assert(!pectin_repeat_candidate(&job, false, false) && !pectin_repeat_candidate(&job, true, true));

      bool cache = i % 2;
      const bool used = cache;
      assert(pectin_close_recording(&job, &cache) == used && !cache && !job.active);
      pectin_record_write(&job, dst.handle, i + 2);
      assert(job.after == i + 1);
      const uint32_t bits[] = {0x7fc01234, 0x80000000u * ((i / 3) & 1), 0x3f800000, 0};
      float color[4];
      memcpy(color, bits, sizeof(bits));
      const bool same = reference_picture(expected, &job, color);
      assert(pectin_remember_picture(&job, got, color, hash_bytes) == same);
      assert(got[3].hash == expected[3].hash && got[3].handle == dst.handle && got[3].gen == i + 1);
   }
}

static void
check_uploads(void)
{
   struct pectin_snapshot table[32] = {0};
   struct pectin_recording job = {0};
   pectin_begin_recording(&job, target, 11, 12);
   assert(!job.hash);
   uint32_t small = 0, large = 0;
   for (uint32_t i = 0; i < 48; ++i) {
      const struct pectin_snapshot entry = {.source.pitch = i + 1, .binding.offset = 32 * i};
      const bool big = i % 3 == 1;
      const uint32_t bytes = 1024 * (i + 1);
      if (big)
         large += bytes;
      else
         small += bytes;
      pectin_record_upload(&job, table, entry, bytes, big);
      assert(job.small == small && job.large == large && job.uploads == (i < 32 ? i + 1 : 32));
   }
   for (uint32_t i = 0; i < 32; ++i)
      assert(table[i].source.pitch == i + 1 && table[i].binding.offset == 32 * i);
   pectin_begin_recording(&job, target, 0, 13);
   assert(!job.small && !job.large && !job.uploads);
}

static void
link_parts(struct pectin_recording *job, unsigned count, uint64_t receipts[12])
{
   pectin_begin_recording(job, target, 0, 1);
   pectin_record_write(job, target.handle, 2);
   struct pectin_target_key other = target;
   other.alpha_pitch++;
   assert(!pectin_can_share(job, other, false, true));
   assert(!pectin_can_share(job, target, true, false));
   for (unsigned i = 0; i < count; ++i) {
      assert(pectin_can_share(job, target, false, true));
      pectin_record_part(job, &receipts[i], i + 1);
   }
   assert(pectin_can_share(job, target, false, true) == (count < 12));
   assert(pectin_can_share(job, target, false, false));
   assert(pectin_repeat_candidate(job, true, false) == !count);
   assert(job->parts == count && job->progress.draws == count * (count + 1) / 2);
   assert(job->progress.ops == (count ? 1u << 30 : 0));
}

static void
check_ownership(unsigned first, unsigned second, bool lost)
{
   struct pectin_slots slots = {.current = 23, .next = 0, .parked = -1};
   struct pectin_recording open = {0};
   uint64_t a[12] = {0}, b[12] = {0};
   link_parts(&open, first, a);
   struct pectin_recording parked = open;
   pectin_transfer_recording(&open, &slots, false);
   assert(!open.parts && !open.active && !pectin_can_share(&open, target, false, false));
   assert(slots.current == 0 && slots.parked == 23);
   link_parts(&open, second, b);
   if (lost) {
      struct drawn history[256];
      for (unsigned i = 0; i < 256; ++i)
         history[i] = (struct drawn){i + 1, 3, 4};
      struct pectin_recording ref_open = open, ref_parked = parked;
      uint64_t expected_a[12] = {0}, expected_b[12] = {0};
      for (unsigned i = 0; i < 12; ++i) {
         ref_open.receipts[i] = &expected_b[i];
         ref_parked.receipts[i] = &expected_a[i];
      }
      int slot = slots.parked;
      reference_lost(&ref_open, NULL);
      reference_lost(&ref_parked, &slot);
      pectin_lose_recordings(&open, &parked, &slots, history);
      assert(parked.active == ref_parked.active && open.active == ref_open.active && slots.parked == slot);
      assert(!open.parts && !parked.parts);
      for (unsigned i = 0; i < 256; ++i)
         assert(!history[i].handle && !history[i].hash && !history[i].gen);
      for (unsigned i = 0; i < 12; ++i) {
         assert(__atomic_load_n(&a[i], __ATOMIC_ACQUIRE) == expected_a[i]);
         assert(__atomic_load_n(&b[i], __ATOMIC_ACQUIRE) == expected_b[i]);
      }
   } else {
      pectin_publish_parts(&open, 101);
      assert(!open.parts);
      open = parked;
      pectin_transfer_recording(&parked, &slots, true);
      assert(!parked.parts && !parked.active && slots.parked == -1 && slots.current == 23);
      pectin_publish_parts(&open, 102);
      pectin_publish_parts(&parked, 103);
      pectin_publish_parts(&open, 104);
      for (unsigned i = 0; i < 12; ++i) {
         assert(__atomic_load_n(&a[i], __ATOMIC_ACQUIRE) == (i < first ? 102 : 0));
         assert(__atomic_load_n(&b[i], __ATOMIC_ACQUIRE) == (i < second ? 101 : 0));
      }
   }
}

int
main(void)
{
   check_picture();
   check_uploads();
   for (unsigned first = 0; first <= 12; ++first)
      for (unsigned second = 0; second <= 12; ++second) {
         check_ownership(first, second, false);
         check_ownership(first, second, true);
      }
   puts("Compositor recording parity passed");
}
