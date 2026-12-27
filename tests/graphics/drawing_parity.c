#include "drawing.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static struct pectin_recording open, parked;
static struct pectin_flights queue = {.slots.parked = -1};
static struct pectin_held_clear held;
static struct pectin_history synced;
static struct pectin_foreign foreign;
static struct pectin_snapshot uploads[PECTIN_UPLOAD_SNAPSHOTS], cache;
static struct mf_bo compact, vertex, params, big;
static uint32_t capacity;
static bool used_cache, no_track, changed, fail_copy, fail_begin;
static enum mf_load_action load;
static float color[4];
static unsigned begins, finishes, copies, drains, projections, waits, wait_order[24];

static bool asynchronous(void) { return true; }
static bool off(const char *name) { return !strcmp(name, "synctrack") && no_track; }
static void copy_job(bool restoring) { assert(false); }
static void save_clear(void) { assert(false); }
static bool begin_clear(void) { assert(false); return false; }
static void finish(bool discard, bool used) { assert(!open.active); finishes++; }
static uint64_t clock_ns(void) { return 0; }
static void elapsed(uint64_t ns) { assert(!ns); }

static void
wait_all(void)
{
   drains++;
   memset(queue.pending, 0, sizeof(queue.pending));
   memset(queue.cache_readers, 0, sizeof(queue.cache_readers));
}

static void
wait_slot(int slot)
{
   assert(slot >= 0 && slot < 24 && queue.pending[slot]);
   wait_order[waits++] = slot;
   queue.pending[slot] = false;
   if (slot == 2)
      queue.pending[8] = false;
}

#include "drawing_reference.inc"

static const struct pectin_order order = {
   .open = &open, .parked = &parked, .queue = &queue, .held = &held,
   .cache = &used_cache, .load = &load, .color = &color, .asynchronous = asynchronous, .off = off,
   .copy_job = copy_job, .save_clear = save_clear, .begin_clear = begin_clear, .finish = finish,
   .wait = wait_all, .clock = clock_ns, .elapsed = elapsed,
};

static struct pectin_texture_fields
fields(const void *draw, uint32_t slot, int fmt)
{
   projections++;
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   struct pectin_texture_fields result = {.surface = surface_fields(s, fmt, true)};
   if (!s->handle)
      result.source = upload_source(s, fmt);
   return result;
}

static struct pectin_client_texture
client(const void *draw, uint32_t slot)
{
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   return (struct pectin_client_texture){
      .client = {s->handle, s->va, s->len, s->surface_id, s->gen, s->gpu_clean != 0},
      .offset = s->bo_offset, .pitch = s->pitch, .alpha_offset = s->alpha_off, .alpha_pitch = s->alpha_pitch,
   };
}

static bool
matches(const void *draw, uint32_t slot, int format, struct pectin_binding binding)
{
   assert(binding.bo);
   return !changed;
}

static struct mf_bo *
allocate(struct pectin_storage storage)
{
   if (storage.pool == PECTIN_POOL_BIG) {
      assert(!cache.binding.bo && !queue.cache_readers[1]);
      if (storage.allocate)
         capacity = storage.allocate;
      return &big;
   }
   assert(storage.pool == PECTIN_POOL_COMPACT || storage.pool == PECTIN_POOL_SMALL);
   return &compact;
}

static bool
copy(const void *draw, uint32_t slot, int format, struct pectin_binding binding, bool cached)
{
   assert(binding.bo == (cached ? &big : &compact));
   copies++;
   return !fail_copy;
}

static bool held_matches(const void *draw) { return false; }

static bool
begin(const void *draw)
{
   const struct mfws_draw *d = draw;
   assert(!open.active);
   begins++;
   if (fail_begin)
      return false;
   pectin_begin_recording(&open, target_key(&d->dst), d->dst.surface_id, d->dst.gen);
   foreign.count = 0;
   return true;
}

static const struct pectin_texture_ops ops = {
   .order = &order, .foreign = &foreign, .synced = &synced, .uploads = uploads,
   .cache = &cache, .capacity = &capacity, .fields = fields, .texture = client, .matches = matches,
   .allocate = allocate, .copy = copy, .held_matches = held_matches, .begin = begin, .wait = wait_slot,
};

static struct mfws_draw draw = {.dst.handle = 900};
static struct stage_draw stages = {.op = MFWS_OP_IMG, .ntex = 2, .used = {true, true}};
static struct pectin_prepared prepared;
static struct pectin_bound bound;

static const char *
prepare(void)
{
   prepared = (struct pectin_prepared){0};
   return pectin_prepare_textures(&ops, &draw, &stages, draw.dst.handle, &prepared);
}

static const char *
bind(bool split)
{
   const struct pectin_draw_plan plan = {.vertex_bytes = 240, .param_bytes = 1024};
   const struct pectin_draw_room room = {
      .active = open.active, .copy = split, .cache_used = used_cache, .commands_fit = true,
      .streams = {&compact, &vertex, &params},
   };
   const struct mfws_ref reads[2] = {{.handle = draw.tex[0].handle}, {.handle = draw.tex[1].handle}};
   bound = (struct pectin_bound){0};
   const struct pectin_binding_status status = pectin_bind_textures(
      &ops, &draw, &stages, draw.dst.handle, reads, &prepared, &plan, &room, NULL, &bound);
   assert(status.ready == (status.reason == NULL));
   return status.reason;
}

static void
uploads_and_switches(void)
{
   static uint8_t pixels[2048 * 1536 * 4];
   assert(!strcmp(prepare(), "tex-dims") && projections == 1);
   draw.tex[0] = draw.tex[1] = (struct mfws_surface){
      .width = 8, .height = 8, .pitch = 32, .len = 256, .bpp = 4, .cpu = pixels,
   };
   assert(!prepare() && !bind(false));
   assert(begins == 1 && open.uploads == 1 && copies == 1);
   assert(bound.buffers[0] == bound.buffers[1] && bound.offsets[0] == bound.offsets[1]);
   assert(!prepare() && prepared.inputs.hits[0] && prepared.inputs.hits[1]);
   assert(!bind(true));
   assert(begins == 2 && finishes == 1 && open.uploads == 1 && copies == 2);

   stages.used[1] = false;
   stages.ntex = 1;
   changed = true;
   assert(!prepare() && !prepared.inputs.hits[0] && !bind(false));
   assert(copies == 3 && open.uploads == 2);
   changed = false;

   draw.tex[0] = (struct mfws_surface){
      .width = 2048, .height = 1536, .pitch = 8192, .len = sizeof(pixels), .bpp = 4, .cpu = pixels,
   };
   assert(!prepare() && prepared.inputs.big_miss && !bind(false));
   assert(used_cache && bound.samples[0].cached && copies == 4 && cache.binding.bo == &big);
   assert(!prepare() && !prepared.inputs.big_miss && !bind(false));
   assert(copies == 4 && bound.buffers[0] == &big);
   queue.pending[1] = queue.cache_readers[1] = true;
   changed = fail_copy = true;
   assert(!prepare() && prepared.inputs.big_miss && !strcmp(bind(false), "stage-or-foreign"));
   assert(copies == 5 && !cache.binding.bo && !open.active && drains == 2);
   changed = fail_copy = false;
   fail_begin = true;
   assert(!prepare() && prepared.inputs.big_miss && !strcmp(bind(false), "begin-batch"));
   assert(copies == 5);
   fail_begin = false;
}

static void
source_generations(void)
{
   struct mfws_surface *s = &draw.tex[0];
   *s = (struct mfws_surface){
      .handle = 47, .va = 4096, .surface_id = 32, .width = 8, .height = 8, .pitch = 32,
      .len = 512, .bpp = 4, .bo_offset = 16, .alpha_off = 44, .alpha_pitch = 19,
   };
   pectin_synced_record(&synced, (struct pectin_content){s->handle, s->va, 7}, false, draw.dst.handle);
   for (unsigned i = 0; i < 8; i++) {
      no_track = i & 1;
      s->gen = 7 + ((i >> 1) & 1);
      s->gpu_clean = (i >> 2) & 1;
      assert(!prepare() && !bind(true));
      assert(bound.buffers[0]->no_sync == reference_clean(s));
      assert(bound.samples[0].clean == s->gpu_clean && bound.samples[0].generation == s->gen);
      assert(bound.samples[0].handle == s->handle && bound.samples[0].offset == s->bo_offset);
      assert(bound.offsets[0] == s->bo_offset && bound.pitch[0] == s->pitch);
      assert(bound.alpha_offset[0] == s->alpha_off && bound.alpha_pitch[0] == s->alpha_pitch);
   }
}

static void
blur_copies(void)
{
   const struct blur_region crop = {24, 29, 43, 38, 20480};
   bound.offsets[0] = 128;
   bound.pitch[0] = 2048;
   for (unsigned i = 0; i < 24; i++)
      queue.jobs[i].target.handle = bound.buffers[0]->handle + i % 2;
   const uint32_t sizes[] = {0, crop.size - 1, crop.size, crop.size + 1};
   for (unsigned i = 0; i < 4; i++) {
      struct mf_bo previous = {.size = sizes[i]};
      memset(queue.pending, 1, sizeof(queue.pending));
      waits = 0;
      struct pectin_blur_copy expected = reference_blur(&bound, crop, sizes[i] ? &previous : NULL);
      unsigned count = waits, expected_order[24];
      memcpy(expected_order, wait_order, count * sizeof(unsigned));
      memset(queue.pending, 1, sizeof(queue.pending));
      waits = 0;
      struct pectin_blur_copy actual = pectin_prepare_blur(&ops, &bound, crop, sizes[i]);
      assert(actual.offset == expected.offset && actual.ready && actual.allocate == expected.allocate);
      assert(count == waits && !memcmp(expected_order, wait_order, count * sizeof(unsigned)));
   }
}

int
main(void)
{
   uploads_and_switches();
   source_generations();
   blur_copies();
   puts("compositor texture binding and blur parity passed");
   return 0;
}
