#include "runtime.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#define SECOND 1000000000ull
#include "runtime_reference.inc"

static uint64_t now;
static uint8_t first;
static unsigned reads, samples, queries;
static char file[256];

static void
read_switches(uint8_t *bytes, size_t capacity)
{
   assert(capacity == 255);
   ++reads;
   memcpy(bytes, file, capacity);
}

static void
check_switches(void)
{
   struct pectin_switches cache = {0};
   const char *edges[] = {"", " ", ",", "\n", "\t", "\r", "x", "/", "\r\n", "\v", "park"};
   for (unsigned i = 0; i < sizeof(edges) / sizeof(edges[0]); i++) {
      for (unsigned j = 0; j < sizeof(edges) / sizeof(edges[0]); j++) {
         snprintf(file, sizeof(file), "%spark%s", edges[i], edges[j]);
         const bool expected = reference_off(file, "park");
         const uint64_t start = cache.next;
         const unsigned before = reads;
         assert(pectin_ws_off(&cache, start, "park", read_switches) == expected);
         assert(cache.next == start + SECOND / 2 && reads == before + 1);
         strcpy(file, expected ? "" : "park");
         assert(pectin_ws_off(&cache, cache.next - 1, "park", read_switches) == expected);
         assert(reads == before + 1);
      }
   }
   memset(file, ' ', sizeof(file));
   memcpy(file + 251, "parkX", 5);
   assert(pectin_ws_off(&cache, cache.next, "park", read_switches));
   memcpy(file, "onepass\0park", 12);
   assert(pectin_ws_off(&cache, cache.next, "onepass", read_switches));
   assert(!pectin_ws_off(&cache, cache.next - 1, "park", read_switches));
   strcpy(file, "onepasses,copytrim\tblurtmu\nclearfold\r\n");
   assert(!pectin_ws_off(&cache, UINT64_MAX, "onepass", read_switches));
   assert(cache.next == SECOND / 2 - 1);
   assert(pectin_ws_off(&cache, 0, "copytrim", read_switches));
   assert(pectin_ws_off(&cache, 0, "blurtmu", read_switches));
   assert(pectin_ws_off(&cache, 0, "clearfold", read_switches));
}

static uint64_t
clock_ns(void)
{
   ++samples;
   return now;
}

static uint8_t
environment(void)
{
   ++queries;
   return first;
}

static void
check_recovery(void)
{
   struct pectin_recovery got = {.next_pause = SECOND}, ref = got;
   first = '0';
   assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_OFF);
   first = '1';
   assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_OFF);
   assert(queries == 1 && !samples && !pectin_ws_dead());
   pectin_ws_force_backend();
   assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_ON);
   pectin_ws_backend_ready(false);
   assert(pectin_ws_dead() && pectin_ws_probe(environment, clock_ns) == PECTIN_WS_OFF);
   pectin_ws_backend_ready(true);
   now = 100 * SECOND;
   for (unsigned i = 1; i <= 40; ++i) {
      struct pectin_held_clear held = {.active = true};
      const uint64_t resume = reference_failure(&ref, now);
      const struct pectin_ws_failure failure = pectin_ws_failure(&got, &held, now);
      assert(failure.number == i && failure.seconds == ref.delay / SECOND);
      assert(held.active == !resume && pectin_ws_dead() == !!resume);
      assert(got.last_failure == ref.last_failure && got.next_pause == ref.next_pause);
      assert(got.delay == ref.delay && got.failures == ref.failures);
      const unsigned before = samples;
      if (resume) {
         now = resume - 1;
         assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_OFF);
         assert(!pectin_ws_resume(&got, clock_ns));
         now++;
         assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_CHECK_RESUME);
         now += 7;
         assert(pectin_ws_resume(&got, clock_ns) && !pectin_ws_dead());
         assert(!pectin_ws_resume(&got, clock_ns));
         assert(samples == before + 4 && got.last_failure == resume);
         ref.last_failure = resume;
      } else {
         assert(!pectin_ws_resume(&got, clock_ns));
         assert(samples == before);
      }
      assert(pectin_ws_probe(environment, clock_ns) == PECTIN_WS_ON && queries == 1);
      if (i % 13 == 0)
         now += 11 * SECOND;
   }
}

static void
check_statistics(void)
{
   struct pectin_ws_statistics expected = {.failures = 40};
   for (unsigned i = 0; i < 128; ++i) {
      const bool clear = i % 5 == 0;
      const uint32_t vertices = clear ? 0 : i * 17;
      pectin_ws_drawn(vertices, clear);
      ++expected.draws;
      expected.hw_clears += clear;
      expected.tris += vertices / 3;
      assert(pectin_ws_log_decline() == (i < 32 ? i + 1 : 0));
      if (i % 9 == 0) {
         pectin_ws_declined();
         ++expected.declined;
      }
      const struct pectin_status status = {.fused = (i & 1) != 0, .pending = (i & 2) != 0};
      assert(pectin_ws_end_encoding(status) == status.pending);
      expected.fused_encs += status.fused;
      const uint64_t start = UINT64_MAX - i, end = i * 167;
      reference_elapsed(&expected.timing, start, end, i % 3 == 0);
      pectin_ws_elapsed(start, end, i % 3 == 0);
      const struct pectin_ws_statistics got = pectin_ws_statistics();
      assert(!memcmp(&got, &expected, sizeof(got)));
   }
}

int
main(void)
{
   check_switches();
   check_recovery();
   check_statistics();
   puts("PASS compositor diagnostic switches, GPU pause and resume, and counters");
}
