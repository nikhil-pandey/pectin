#include "order.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static struct pectin_recording open, parked;
static struct pectin_flights queue;
static struct pectin_held_clear held;
static enum mf_load_action load, parked_load;
static float color[4];
static bool cache, async, fail_begin, lose_parked, no_fold;
static const struct pectin_target_key large = {7, 128, 32, 1024, 1024, 4096};
static const struct pectin_target_key small = {9, 144, 16, 32, 64, 128};
enum { FLUSH_FOR = PECTIN_SUBMIT_OPEN + 1, NOWAIT };
static struct events {
   unsigned count;
   char list[96];
   uint64_t time, elapsed;
} events;

static void
note(char event)
{
   assert(events.count < sizeof(events.list));
   events.list[events.count++] = event;
}

static bool asynchronous(void) { return async; }
static bool off(const char *name) { return !strcmp(name, "clearfold") && no_fold; }
static uint64_t clock_ns(void) { return events.time += 17; }
static void elapsed(uint64_t ns) { events.elapsed += ns; }
static void save_clear(void) { note('H'); }
static void wait_all(void) { note('W'); queue.pending[1] = false; }

static void
copy_job(bool restoring)
{
   if (restoring) {
      note('R');
      open = parked;
      load = parked_load;
   } else {
      note('P');
      parked = open;
      parked_load = load;
   }
}

static bool
begin_clear(void)
{
   note('B');
   assert(!held.active && !open.active);
   if (fail_begin)
      return false;
   open.active = true;
   open.progress.draws = 0;
   open.target.handle = held.handle;
   open.before = held.generation;
   memcpy(color, held.color, sizeof(color));
   load = MF_LOAD_CLEAR;
   return true;
}

static void
finish(bool discard, bool used)
{
   assert(!open.active && !cache);
   note(discard ? 'D' : used ? 'C' : 'S');
   if (!discard && lose_parked) {
      parked.active = false;
      queue.slots.parked = -1;
   }
   if (!discard && async) {
      queue.pending[1] = true;
      queue.jobs[1].sequence++;
   }
}

static const struct pectin_order driver = {
   &open, &parked, &queue, &held, &cache, &load, &color, asynchronous, off, copy_job, save_clear,
   begin_clear, finish, wait_all, clock_ns, elapsed,
};

#include "order_reference.inc"

static void
reset(unsigned flags)
{
   open = (struct pectin_recording){.active = (flags & 1) != 0, .target = small, .before = 123,
                                    .progress.draws = (flags >> 1) & 1};
   parked = (struct pectin_recording){.active = (flags & 4) != 0, .target = large, .before = 451,
                                      .progress.draws = 1};
   load = flags & 8 ? MF_LOAD_CLEAR : MF_LOAD_LOAD;
   parked_load = MF_LOAD_LOAD;
   color[0] = -0.0f;
   color[1] = 0.25f;
   color[2] = color[3] = 1.0f;
   held = (struct pectin_held_clear){.generation = 11, .handle = 7, .active = (flags & 16) != 0};
   cache = flags & 32;
   async = flags & 64;
   fail_begin = flags & 128;
   lose_parked = flags & 256;
   no_fold = flags & 512;
   queue.slots = (struct pectin_slots){.current = 2, .next = 3, .last = 1, .parked = parked.active ? 0 : -1};
   queue.pending[1] = flags & 1024;
   queue.jobs[1].sequence = 44;
   events = (struct events){0};
}

static void
check_run(unsigned flags, unsigned request)
{
   const uint32_t handle = flags & 2048 ? 7 : 9;
   reset(flags);
   const uint64_t expected = reference_run(request, handle);
   const struct events log = events;
   const struct pectin_held_clear saved = held;
   const struct pectin_slots slots = queue.slots;
   const bool active = open.active, aside = parked.active, used = cache, pending = queue.pending[1];

   reset(flags);
   uint64_t result;
   if (request == FLUSH_FOR)
      result = pectin_order_flush_for(&driver, &handle, 1);
   else if (request == NOWAIT)
      result = pectin_order_nowait(&driver);
   else
      result = pectin_order_submit(&driver, request);
   assert(result == expected && events.count == log.count);
   assert(!memcmp(events.list, log.list, log.count) && events.time == log.time && events.elapsed == log.elapsed);
   assert(open.active == active && parked.active == aside && cache == used && queue.pending[1] == pending);
   assert(!memcmp(&queue.slots, &slots, sizeof(slots)));
   assert(held.active == saved.active && held.handle == saved.handle && held.generation == saved.generation);
   assert(!memcmp(held.color, saved.color, sizeof(saved.color)));
}

static bool touched;
static bool tracing(void) { return true; }
static bool touches(const void *batch, const void *rect) { assert(batch && rect); return touched; }
static bool traced, writes, samples, untouched;
static void
trace(uint32_t dst, bool w, bool s, bool u)
{
   assert(dst == small.handle && !traced);
   traced = true;
   writes = w;
   samples = s;
   untouched = u;
}

static void
check_access(unsigned flags)
{
   const bool aside = flags & 1;
   reset(64 | (aside ? 4 : 3));
   open.target = large;
   struct mf_bo home[2] = {{.handle = large.handle, .surface_id = 21}, {.handle = flags & 2 ? small.handle : 77}};
   struct mf_bo copy[2] = {home[0], {.handle = 81, .surface_id = flags & 4 ? 21 : 22}};
   struct mf_bo external = {.handle = 88, .surface_id = flags & 8 ? 21 : 25};
   struct mf_bo *bos[] = {&home[0], &home[1], &external};
   const struct mfws_ref reads[] = {{flags & 16 ? large.handle : 17, 0}, {19, flags & 32 ? 12 : 0}};
   struct mf_rect rect = {0, 0, 1, 1};
   struct pectin_job_view view = {
      .home = home, .batch = aside ? copy : home, .size = sizeof(home), .buffers = bos, .count = 3,
      .target = {large.handle, 12}, .dst = {small.handle, 21}, .reads = reads, .nreads = 2,
      .raster = {large.handle, large.va, large.offset, large.width, large.height, large.pitch},
      .rect = flags & 64 ? &rect : NULL, .touches = touches, .tracing = tracing, .trace = trace,
   };
   if (flags & 128)
      view.raster.pitch++;
   touched = flags & 256;
   const bool reads_dst = reference_reads(&view);
   const bool clean = view.rect && view.raster.pitch == large.pitch && !touched;
   const bool passes = !reads_dst && (!(flags & 16) || clean) && !(flags & 32);
   const struct pectin_batch candidate = {.active = !aside, .parked = aside, .draws = !aside};
   traced = false;
   pectin_order_switch(&driver, flags & 512 ? NULL : &small, candidate, 2048, &view);
   assert(traced && writes == reads_dst && samples == !!(flags & 48) && untouched == clean);
   assert(parked.active == passes && !open.active);
   if (passes && !aside)
      assert(queue.slots.parked == 2 && queue.slots.current == 3);
   if (!passes && aside)
      assert(queue.slots.parked == -1 && queue.slots.current == 0);
}

int
main(void)
{
   for (unsigned flags = 0; flags < 4096; ++flags)
      for (unsigned request = PECTIN_QUEUE; request <= NOWAIT; ++request)
         check_run(flags, request);
   for (unsigned flags = 0; flags < 1024; ++flags)
      check_access(flags);
   reset(1 | 8);
   assert(pectin_order_clear(&driver, small) == PECTIN_ORDER_REPLACE);
   assert(pectin_order_clear(&driver, large) == PECTIN_ORDER_REJECT);
   assert(!pectin_order_take(&driver, small, false));
   memset(color, 0, sizeof(color));
   assert(pectin_order_take(&driver, small, false) && !open.active);
   assert(pectin_order_clear(&driver, large) == PECTIN_ORDER_BEGIN);
   puts("PASS 28672 compositor submission sequences and 1024 parked dependency checks");
}
