#include "scanout.h"
#include "runtime.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static struct pectin_recording open, parked;
static struct pectin_flights queue;
static struct pectin_held_clear held;
static struct pectin_displays displays;
static enum mf_load_action load;
static float color[4];
static bool cache, initialized;
static struct mfws_surface src;
static const struct mfws_surface back = {
   .handle = 8, .va = 4096, .bo_offset = 128, .width = 320, .height = 180, .pitch = 1280,
   .fmt = MFWS_FMT_BGRA8, .len = 256000, .bpp = 4,
};
static uint32_t handle;
static int damage[96][4];
static enum { TILES, PRESENT_BGRA, PRESENT_FP16, DETACH } operation;
static enum { READY, INACTIVE, UNINITIALIZED, DEAD, DISABLED, UNPAIRED, WRONG_HANDLE,
              PARKED, DEFERRED, CLEAR, FAIL_SUBMIT, FAIL_BEGIN, FAIL_COPY, FAIL_ROOM,
              FAIL_PIPELINE, FAIL_DRAW, STORED, MISMATCH } scenario;

struct result {
   unsigned count;
   char events[32];
   bool accepted, active, parked, held, paired, dead;
   struct pectin_draw_progress progress;
   uint64_t draws, tris;
   struct mf_rect damage[96];
   struct mf_draw draw;
};
static struct result actual;

static void
note(char event)
{
   assert(actual.count < sizeof(actual.events));
   actual.events[actual.count++] = event;
}

static bool asynchronous(void) { return true; }
static uint64_t clock_ns(void) { return 0; }
static void elapsed(uint64_t ns) { assert(!ns); }
static void wait_all(void) { note('W'); }
static void save_clear(void) { note('H'); }

static bool
off(const char *name)
{
   if (!strcmp(name, "clearfold"))
      return false;
   note(!strcmp(name, "onepass") ? 'O' : 'T');
   return scenario == DISABLED;
}

static void
copy_job(bool restoring)
{
   assert(restoring);
   note('R');
   open = parked;
}

static bool
begin_clear(void)
{
   assert(!held.active && !open.active);
   note('C');
   open.active = true;
   open.progress.draws = 0;
   load = MF_LOAD_CLEAR;
   return true;
}

static void
finish(bool discard, bool used)
{
   assert(!open.active);
   note(discard ? 'D' : 'F');
   damage[0][0]++; /* standalone copies must already have read this rectangle */
   if (scenario == FAIL_SUBMIT)
      pectin_ws_backend_ready(false);
}

static const struct pectin_order order = {
   .open = &open, .parked = &parked, .queue = &queue, .held = &held,
   .cache = &cache, .load = &load, .color = &color, .asynchronous = asynchronous, .off = off,
   .copy_job = copy_job, .save_clear = save_clear, .begin_clear = begin_clear, .finish = finish,
   .wait = wait_all, .clock = clock_ns, .elapsed = elapsed,
};

static struct pectin_output
output(void)
{
   assert(open.active);
   note('Q');
   return (struct pectin_output){
      .handle = back.handle, .draws = open.progress.draws, .second = src.fmt == MFWS_FMT_RGBA16F,
      .stored = scenario == STORED, .copy = operation == DETACH,
   };
}

static bool
begin(const struct mfws_surface *surface)
{
   assert(surface == &src && !open.active);
   note('B');
   if (scenario == FAIL_BEGIN)
      return false;
   load = MF_LOAD_LOAD;
   pectin_begin_recording(&open, target_key(surface), 0, 0);
   return true;
}

static bool
copy(const struct pectin_scanout *display, const struct mf_rect *rects, uint32_t n, bool standalone)
{
   assert(display->client.handle == back.handle && display->offset == back.bo_offset);
   assert(open.active && n <= 96);
   note(standalone ? 'A' : 'X');
   memcpy(actual.damage, rects, n * sizeof(*rects));
   return scenario != FAIL_COPY;
}

static struct mf_bo compact, vertices, params;
static struct mf_job job = {.bos = {&compact, &params}, .bo_count = 2};
static const uint32_t foreign;

static struct pectin_stream_buffers
streams(void)
{
   return (struct pectin_stream_buffers){&compact, &vertices, &params};
}

static bool
has_room(const struct mf_job *current, uint32_t bcl_bytes, uint32_t indirect_bytes)
{
   assert(open.active && current == &job && bcl_bytes == 1024 && indirect_bytes == 4096);
   note('L');
   return scenario != FAIL_ROOM;
}

static const struct pectin_draw_job draw_job = {
   .job = &job, .buffers = job.bos, .count = &job.bo_count, .foreign = &foreign,
   .second_store = &job.color1_store, .copy = &job.has_copy, .streams = streams, .has_room = has_room,
};

static struct pectin_draw_room
room(struct mf_bo *const **buffers, uint32_t bcl_bytes, uint32_t indirect_bytes)
{
   assert(bcl_bytes == 1024 && indirect_bytes == 4096);
   static struct mf_bo *bos[] = {&compact, &params};
   *buffers = bos;
   note('L');
   return (struct pectin_draw_room){
      .usage = {open.progress.vb_used, open.progress.param_used}, .streams = {&compact, &vertices, &params},
      .count = 2, .active = true, .commands_fit = scenario != FAIL_ROOM,
   };
}

static const struct mf_render_pipeline *
pipeline(uint64_t key)
{
   static struct mf_render_pipeline pipe;
   assert(key == (1ull << 60));
   note('P');
   return scenario == FAIL_PIPELINE ? NULL : &pipe;
}

static bool
encode(const struct pectin_draw_bindings *bindings, const struct pectin_quad *quad)
{
   const struct pectin_quad expected = pectin_full_quad(0, 0, (struct pectin_color){0}, true);
   assert(!memcmp(quad, &expected, sizeof(expected)));
   note('E');
   draw_record(&actual.draw, *bindings, NULL);
   damage[0][0]++; /* conversion coverage is read only after drawing */
   if (scenario == FAIL_DRAW) {
      struct drawn drawn[256] = {0};
      struct pectin_recovery recovery = {0};
      pectin_lose_recordings(&open, &parked, &queue.slots, drawn);
      pectin_ws_failure(&recovery, &held, clock_ns());
      return false;
   }
   return true;
}

static void
store(const struct mf_rect *rects, uint32_t n)
{
   assert(n <= 96);
   note('S');
   memcpy(actual.damage, rects, n * sizeof(*rects));
}

static void
destroy(bool reset_twin)
{
   assert(!open.active);
   note(reset_twin ? 'Z' : 'K');
}

static const struct pectin_scanout_ops ops = {
   .order = &order, .displays = &displays, .output = output, .fields = display_fields, .target = target_key,
   .scanout = scanout_storage, .begin = begin, .copy = copy, .job = &draw_job, .pipeline = pipeline,
   .encode = encode, .store = store, .destroy = destroy,
};

#include "scanout_reference.inc"

static struct result
run(bool reference, int n)
{
   memset(&actual, 0, sizeof(actual));
   src = back;
   src.handle = 7;
   src.va = 8192;
   if (operation == PRESENT_FP16) {
      src.fmt = MFWS_FMT_RGBA16F;
      src.pitch *= 2;
      src.len *= 2;
      src.bpp = 8;
   }
   if (scenario == MISMATCH)
      src.width--;
   for (int i = 0; i < 96; i++)
      for (int j = 0; j < 4; j++)
         damage[i][j] = 4 * i + j;
   handle = back.handle + (scenario == WRONG_HANDLE);
   initialized = scenario != UNINITIALIZED;
   pectin_ws_backend_ready(scenario != DEAD);
   displays = (struct pectin_displays){0};
   if (scenario != UNPAIRED)
      pectin_pair_scanout(&displays, target_key(&src), scanout_storage(&back));
   open = (struct pectin_recording){
      .target = target_key(&src), .active = scenario != INACTIVE, .progress = {120, 2048, 3, 8},
   };
   if (scenario == MISMATCH)
      open.target.width++;
   held = (struct pectin_held_clear){.active = scenario == DEFERRED, .handle = 5};
   parked = (struct pectin_recording){0};
   queue = (struct pectin_flights){.slots.parked = -1};
   if (scenario == PARKED) {
      parked = open;
      queue.slots.parked = 2;
      open.target.handle++;
   }
   load = MF_LOAD_LOAD;
   if (scenario == CLEAR) {
      load = MF_LOAD_CLEAR;
      open.progress.draws = 0;
   }
   const struct pectin_ws_statistics before = pectin_ws_statistics();
   const bool no_damage = n <= 0 || n > 96 ||
      (operation == PRESENT_FP16 && (scenario == FAIL_DRAW || scenario == FAIL_ROOM || scenario == FAIL_PIPELINE));
   const int (*rects)[4] = no_damage ? NULL : damage;
   if (operation == DETACH) {
      if (reference)
         reference_detach();
      else
         pectin_detach_scanout(&ops, initialized, handle);
   } else if (operation == TILES) {
      actual.accepted = reference ? reference_tiles(n) :
         pectin_copy_scanout(&ops, initialized, &src, &back, rects, n);
   } else {
      actual.accepted = reference ? reference_present(n) :
         pectin_present_scanout(&ops, initialized, &src, handle, rects, n);
   }
   const struct pectin_ws_statistics after = pectin_ws_statistics();
   actual.draws = after.draws - before.draws;
   actual.tris = after.tris - before.tris;
   actual.active = open.active;
   actual.parked = parked.active;
   actual.held = held.active;
   actual.dead = pectin_ws_dead();
   actual.paired = pectin_find_scanout(&displays, target_key(&src)) != NULL;
   actual.progress = open.progress;
   return actual;
}

int
main(void)
{
   unsigned cases = 0;
   const int counts[] = {-1, 0, 1, 96, 97};
   for (operation = TILES; operation <= DETACH; operation++) {
      for (scenario = READY; scenario <= MISMATCH; scenario++) {
         for (unsigned i = 0; i < (operation == DETACH ? 1 : 5); i++) {
            const struct result expected = run(true, counts[i]);
            const struct result observed = run(false, counts[i]);
            assert(observed.accepted == expected.accepted && observed.active == expected.active);
            assert(observed.parked == expected.parked && observed.held == expected.held);
            assert(observed.dead == expected.dead && observed.paired == expected.paired);
            assert(observed.draws == expected.draws && observed.tris == expected.tris);
            assert(observed.count == expected.count && !memcmp(observed.events, expected.events, expected.count));
            assert(!memcmp(&observed.progress, &expected.progress, sizeof(expected.progress)));
            assert(!memcmp(observed.damage, expected.damage, sizeof(expected.damage)));
            assert(!memcmp(&observed.draw, &expected.draw, sizeof(expected.draw)));
            cases++;
         }
      }
   }
   printf("PASS %u compositor scanout sequences\n", cases);
   return 0;
}
