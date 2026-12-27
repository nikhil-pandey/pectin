/* Pass ordering, held clears and WindowServer flush decisions. */
#include "schedule.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "schedule_reference.inc"

static void
check_switches(void)
{
   for (unsigned i = 0; i < 128; ++i) {
      struct pectin_target t = {
         .parked = i & 1, .active = i & 2, .passes = i & 4, .before = i & 8,
      };
      t.same_parked = t.parked && !t.before && (i & 16);
      t.same_open = t.active && !t.before && (i & 32);
      const bool can_park = !t.parked && t.active && (i & 64);
      const struct pectin_switch ref = reference_switch(t, can_park);
      const struct pectin_switch plan = pectin_switch_target(t);
      const bool parked = plan.try_park && can_park;
      assert(ref.restore == plan.restore);
      assert(ref.try_park == parked);
      assert(ref.submit == (plan.submit && (!parked || t.before)));
   }
   for (unsigned i = 0; i < 8; ++i) {
      bool active = i & 1, draws = i & 2, same = i & 4;
      const struct pectin_clear_pass plan = pectin_clear_pass(active, draws, same);
      assert(plan.submit == (active && draws));
      if (active && draws)
         active = false;
      assert(plan.begin == !active);
      assert(plan.replace == (active && same && !draws));
   }
}

static void
check_clears(void)
{
   const float colors[][4] = {{0}, {-0.0f, 0, -0.0f, 0}, {0, 0, 0, 1}, {0, NAN, 0, 0}};
   for (unsigned i = 0; i < 64; ++i) {
      const bool active = i & 1, load = i & 2, dead = i & 4;
      const uint32_t dst = i & 8 ? 17 : 19;
      const bool same = dst == 17 && (i & 16);
      const uint64_t gen = i & 32 ? UINT64_MAX : 0;
      const struct pectin_held_clear held = {.active = active, .handle = 17, .generation = gen};
      struct pectin_held_clear expected = held, actual = held;
      const struct pectin_clear_start ref = reference_begin(&expected, dst, 256, same, load);
      const struct pectin_clear_start pass = pectin_begin_clear(&actual, dst, 256, same, load);
      assert(pass.submit == ref.submit && pass.fold == ref.fold && pass.generation == ref.generation);
      assert(expected.active == actual.active);

      for (unsigned c = 0; c < 4; ++c) {
         for (unsigned o = 0; o <= 4; ++o) {
            const float *open = o == 4 ? NULL : colors[o];
            expected = actual = held;
            memcpy(expected.color, colors[c], sizeof(expected.color));
            memcpy(actual.color, colors[c], sizeof(actual.color));
            const uint32_t taken = reference_take(&expected, dead, same, open);
            assert(pectin_take_clear(&actual, dead, same, open) == taken && expected.active == actual.active);
            assert(memcmp(expected.color, actual.color, sizeof(actual.color)) == 0);
         }
      }

      /* Draws have at most two inputs. A selective flush can have many. */
      uint32_t reads[65] = {0};
      for (unsigned n = 0; n <= 65; ++n) {
         for (unsigned at = 0; at <= n; ++at) {
            if (at < n)
               reads[at] = held.handle;
            const uint32_t *list = n ? reads : NULL;
            assert(pectin_needs_clear(&held, dst, same, list, n) == reference_needed(&held, dst, same, list, n));
            assert(pectin_needs_clear(&held, 0, true, list, n) == (active && at < n));
            if (at < n)
               reads[at] = 0;
         }
      }
   }
}

static void
check_flushes(void)
{
   /* Normal switch, full wait, held-clear replay, submit all and submit open.
    * The synchronous backend drains the queue for both explicit submits. */
   const struct pectin_flush sync[] = {
      {false, false, false}, {true, true, true}, {false, true, false}, {true, true, true}, {true, true, true},
   };
   const struct pectin_flush async[] = {
      {false, false, false}, {true, true, true}, {false, true, false}, {true, true, false}, {false, true, false},
   };
   for (unsigned mode = PECTIN_QUEUE; mode <= PECTIN_SUBMIT_OPEN; ++mode) {
      const struct pectin_flush a = pectin_flush_plan(mode, false), b = pectin_flush_plan(mode, true);
      assert(memcmp(&a, &sync[mode], sizeof(a)) == 0);
      assert(memcmp(&b, &async[mode], sizeof(b)) == 0);
   }
   for (unsigned i = 0; i < 16; ++i) {
      const bool active = i & 1, parked = i & 2, held = i & 4, dead = i & 8;
      for (unsigned k = 0; k <= 24; ++k) {
         bool slots[24] = {0};
         if (k < 24)
            slots[k] = true;
         const struct pectin_status ref = reference_status(slots, active, parked, held, dead);
         const struct pectin_status status = pectin_schedule_status(slots, active, parked, held, dead);
         assert(memcmp(&ref, &status, sizeof(ref)) == 0);
      }
   }
}

int
main(void)
{
   check_switches();
   check_clears();
   check_flushes();
   puts("PASS compositor target switching, held clears and flush scheduling");
   return 0;
}
