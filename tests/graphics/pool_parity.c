#include "pool.h"
#include "runtime.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static struct pectin_recording open, parked;
static struct pectin_flights queue;
static struct pectin_held_clear held;
static struct pectin_displays displays;
static struct mfws_surface held_dst;
static enum mf_load_action load;
static float color[4];
static bool cache, async, reference, disable_twin, disable_coverage, fail_wait, fail_create;
static unsigned rejects;
static uint64_t receipts[13];
static struct result {
   uint64_t before, hash, fused, published[13];
   uint32_t count, attempts, accepted, active, aside, deferred, dead, pending, slot;
   uint32_t format, separate, alpha_offset, twin, paired, bbox, covered, cleared;
   uint32_t target, parts, last_receipt;
   struct pectin_draw_progress progress;
   float color[4];
   char events[64];
} result;

static void
note(char event)
{
   assert(result.count < sizeof(result.events));
   result.events[result.count++] = event;
}

static bool asynchronous(void) { return async; }
static uint64_t clock_ns(void) { return 0; }
static void elapsed(uint64_t ns) { assert(!ns); }
static void save_clear(void) { assert(false); }
static bool begin_clear(void);

static bool
off(const char *name)
{
   if (!strcmp(name, "onepass")) {
      note('O');
      return disable_twin;
   }
   if (!strcmp(name, "tilecover")) {
      note('T');
      return disable_coverage;
   }
   return false;
}

static void
copy_job(bool restoring)
{
   assert(restoring);
   note('R');
   open = parked;
   load = MF_LOAD_LOAD;
}

static void
finish(bool discard, bool used)
{
   assert(!open.active && !discard && !used);
   note('S');
   pectin_publish_parts(&open, 100 + queue.slots.current);
   if (async) {
      queue.pending[queue.slots.current] = true;
      queue.slots = pectin_submitted(queue.slots);
   }
}

static void
wait_all(void)
{
   note('W');
   memset(queue.pending, 0, sizeof(queue.pending));
}

static const struct pectin_order order = {
   .open = &open, .parked = &parked, .queue = &queue, .held = &held, .cache = &cache,
   .load = &load, .color = &color, .asynchronous = asynchronous, .off = off,
   .copy_job = copy_job, .save_clear = save_clear, .begin_clear = begin_clear,
   .finish = finish, .wait = wait_all, .clock = clock_ns, .elapsed = elapsed,
};

static struct pectin_pool_source
source(const struct mfws_surface *dst)
{
   return (struct pectin_pool_source){dst->gen, dst->surface_id, held.active && same_surface(dst, &held_dst)};
}

static void
wait_slot(int slot)
{
   assert(slot == queue.slots.current);
   note('0' + slot);
   queue.pending[slot] = false;
   if (fail_wait)
      pectin_ws_backend_ready(false);
}

static bool
create(const struct mfws_surface *dst, struct pectin_raster_storage raster,
       const struct pectin_scanout *twin, const float *clear)
{
   assert(!open.active && !pectin_ws_dead());
   note('B');
   result.format = raster.format;
   result.separate = raster.separate_alpha;
   result.alpha_offset = raster.alpha_offset;
   result.twin = twin ? twin->client.handle : 0;
   result.cleared = clear != NULL;
   load = clear ? MF_LOAD_CLEAR : MF_LOAD_LOAD;
   if (clear)
      memcpy(color, clear, sizeof(color));
   memcpy(result.color, color, sizeof(color));
   return !fail_create;
}

static void
configure(bool paired, bool bbox, bool tile_cover)
{
   note('F');
   result.paired = paired;
   result.bbox = bbox;
   result.covered = tile_cover;
}

static void
destroy(const char *fault)
{
   assert(!open.active);
   if (fault)
      assert(!strcmp(fault, "job begin failed"));
   note(fault ? 'X' : 'D');
}

static bool
attach(struct mf_job *part, uint32_t *draws)
{
   assert(open.active);
   note('A');
   if (result.attempts++ < rejects)
      return false;
   *draws = part->draw_count;
   return true;
}

static const struct pectin_pool pool = {
   .order = &order, .displays = &displays, .target = target_key, .source = source, .wait = wait_slot,
   .create = create, .configure = configure, .destroy = destroy, .attach = attach,
};

#include "pool_reference.inc"

static bool
begin_clear(void)
{
   assert(!held.active);
   note('H');
   /* This pointer aliases the held storage in the order controller. */
   return reference ? reference_begin(&held_dst, held.color) : pectin_begin_pooled(&pool, &held_dst, held.color);
}

static void
reset(const struct mfws_surface *dst, unsigned flags)
{
   memset(&result, 0, sizeof(result));
   memset(color, 0, sizeof(color));
   memset(receipts, 0, sizeof(receipts));
   load = MF_LOAD_LOAD;
   open = (struct pectin_recording){0};
   parked = (struct pectin_recording){0};
   queue = (struct pectin_flights){.slots = {3, 4, 1, -1}};
   held_dst = *dst;
   held = (struct pectin_held_clear){.handle = dst->handle, .generation = 77, .color = {-0.0f, 0.5f, 1, 1}};
   displays = (struct pectin_displays){0};
   async = !(flags & 1);
   fail_wait = flags & 2;
   fail_create = flags & 4;
   disable_twin = flags & 8;
   disable_coverage = flags & 16;
   pectin_ws_backend_ready(true);
}

enum operation { BEGIN, JOIN, OTHERS };

static void
run(enum operation op, int format, unsigned flags, bool original)
{
   reference = original;
   struct mfws_surface dst = {
      .handle = 7, .va = 8192, .bo_offset = 64, .width = 128, .height = 64, .pitch = 1024,
      .fmt = format, .surface_id = 4, .gen = 91,
   };
   if (format == MFWS_FMT_XR10_2P) {
      dst.alpha_off = 65536;
      dst.alpha_pitch = 128;
   }
   reset(&dst, flags);
   if (op == BEGIN) {
      if (flags & 32) {
         struct pectin_scanout twin = {.client.handle = 41};
         pectin_pair_scanout(&displays, target_key(&dst), twin);
      }
      const unsigned previous = (flags >> 6) & 3;
      held.active = previous != 0;
      if (previous == 2)
         held_dst.va++;
      if (previous == 3)
         held.handle = ++held_dst.handle;
      if (flags & 256)
         held.generation = 0;
      const float rgba[4] = {0.25f, 0.75f, -0.0f, 1};
      const float *clear = flags & 512 ? rgba : NULL;
      result.accepted = reference ? reference_begin(&dst, clear) : pectin_begin_pooled(&pool, &dst, clear);
   } else {
      const bool initialized = !(flags & 32);
      pectin_ws_backend_ready(!(flags & 64));
      held.active = flags & 128;
      if (flags & 256) {
         open.active = true;
         open.target = target_key(&dst);
         open.progress.draws = 1;
         if (flags & 512)
            open.target.va++;
         if (flags & 1024) {
            open.parts = 12;
            for (unsigned i = 0; i < open.parts; i++)
               open.receipts[i] = &receipts[i];
         }
      }
      if (flags & 2048) {
         parked.active = true;
         parked.target = target_key(&dst);
         parked.progress.draws = 2;
         queue.slots.parked = 2;
      }
      if (op == JOIN) {
         struct mf_job part = {.draw_count = 3};
         rejects = (flags >> 3) & 3;
         result.accepted = reference ? reference_join(initialized, &dst, &part, &receipts[12]) :
            pectin_join_part(&pool, initialized, &dst, &part, &receipts[12]);
      } else if (initialized) {
         if (reference)
            reference_others(&dst);
         else
            pectin_submit_others(&pool, &dst);
      }
   }
   const struct pectin_ws_statistics before = pectin_ws_statistics();
   result.pending = reference ? pectin_ws_end_encoding(
      pectin_schedule_status(queue.pending, open.active, parked.active, held.active, pectin_ws_dead())) :
      pectin_end_encoding(&order);
   result.fused = pectin_ws_statistics().fused_encs - before.fused_encs;
   result.active = open.active;
   result.aside = parked.active;
   result.deferred = held.active;
   result.dead = pectin_ws_dead();
   result.slot = queue.slots.current;
   result.before = open.before;
   result.hash = open.hash;
   result.target = open.target.handle;
   result.progress = open.progress;
   result.parts = open.parts;
   assert(open.parts <= 12);
   if (open.parts)
      result.last_receipt = open.receipts[open.parts - 1] == &receipts[12];
   for (unsigned i = 0; i < 13; i++)
      result.published[i] = __atomic_load_n(&receipts[i], __ATOMIC_ACQUIRE);
}

int
main(void)
{
   const int formats[] = {MFWS_FMT_BGRA8, MFWS_FMT_RGBA16F, MFWS_FMT_XR10_2P, MFWS_FMT_RG16U};
   unsigned cases = 0;
   for (enum operation op = BEGIN; op <= OTHERS; op++) {
      for (unsigned i = 0; i < 4096; i++) {
         int format = op == BEGIN ? formats[i >> 10] : MFWS_FMT_BGRA8;
         run(op, format, i, true);
         struct result expected;
         memcpy(&expected, &result, sizeof(result));
         run(op, format, i, false);
         assert(!memcmp(&expected, &result, sizeof(result)));
         cases++;
      }
   }
   printf("PASS %u pooled job and shared pass sequences\n", cases);
   return 0;
}
