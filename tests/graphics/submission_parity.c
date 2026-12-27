#include "submission.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "submission_reference.inc"

static int visited[24], n;
static void visit(const void *context, int slot)
{
   assert(context == &visited && n < 24);
   visited[n++] = slot;
}

static void compare(struct pectin_slots got, struct pectin_slots expected)
{
   assert(!memcmp(&got, &expected, sizeof got));
}

int main(void)
{
   for (int start = 0; start <= 24; ++start) {
      n = 0;
      pectin_visit_slots(start, &visited, visit);
      assert(n == 24);
      for (int i = 0; i < n; ++i)
         assert(visited[i] == (start + i) % 24);
   }
   for (int i = 0; i < 24; ++i) {
      for (int j = 0; j < 24; ++j) {
         for (int parked = -1; parked < 24; ++parked) {
            struct pectin_slots s = {i, j, 9, parked};
            struct pectin_slots expected = s;
            expected.last = i;
            compare(pectin_submitted(s), advance(expected));
            if (parked < 0) {
               expected = s;
               expected.parked = i;
               compare(pectin_park(s), advance(expected));
            } else {
               compare(pectin_restore(s), (struct pectin_slots){parked, i, 9, -1});
            }
         }
      }
   }
   const uint64_t gaps[] = {0, 1, 9999999999ull, 10000000000ull, 10000000001ull, UINT64_MAX};
   for (unsigned g = 0; g < sizeof gaps / sizeof gaps[0]; ++g) {
      struct pectin_recovery s = {.next_pause = 1000000000ull};
      for (int i = 0; i < 128; ++i) {
         uint64_t now = s.last_failure + gaps[g];
         struct pectin_recovery want = failed(s, now);
         s = pectin_failure(s, now);
         assert(s.last_failure == want.last_failure && s.failures == want.failures &&
                s.delay == want.delay && s.next_pause == want.next_pause);
         s.last_failure += s.delay;
      }
   }
   puts("PASS compositor queue rotation, wait order and failure recovery");
}
