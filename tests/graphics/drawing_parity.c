#include "render.h"
#include "params.h"
#include "runtime.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static bool mfws_off(const char *name) { return false; }
#include "pipeline.h"

static struct pectin_recording open, parked;
static struct pectin_flights queue = {.slots.parked = -1};
static struct pectin_held_clear held;
static struct pectin_history synced;
static struct pectin_foreign foreign;
static struct pectin_snapshot uploads[PECTIN_UPLOAD_SNAPSHOTS], cache;
static struct mf_bo compact, vertex, params, big;
static struct pectin_upload_pool pool = {.compact = {&compact}};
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
create_upload(uint32_t bytes, const char *name, const char *label, bool cached)
{
   if (cached) {
      assert(!cache.binding.bo && !queue.cache_readers[1]);
      return &big;
   }
   assert(!strcmp(name, "mfws_upload_sm"));
   return &compact;
}

static void destroy_upload(struct mf_bo *bo) { assert(bo == &big); }

/* These draws use compact, small and cached uploads only. */
static const struct pectin_upload_ops allocator = {.create = create_upload, .destroy = destroy_upload};

static bool
copy(const void *draw, uint32_t slot, int format, struct pectin_binding binding, bool cached)
{
   if (cached)
      assert(!cache.binding.bo && !queue.cache_readers[1]);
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
   .cache = &cache, .pool = &pool, .fields = fields, .texture = client, .matches = matches,
   .allocator = &allocator, .copy = copy, .held_matches = held_matches, .begin = begin, .wait = wait_slot,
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

#include "drawing_reference.inc"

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

static bool reference, locked;
static unsigned attempts, replacements, starts, fallbacks;

static void
replace_color(const struct pectin_color *value)
{
   assert(locked && open.active);
   replacements++;
   load = MF_LOAD_CLEAR;
   memcpy(color, value->rgba, sizeof(color));
}

static bool
start_clear(const struct mfws_surface *dst, const struct pectin_color *value)
{
   assert(locked && !open.active);
   starts++;
   if (fail_begin)
      return false;
   pectin_begin_recording(&open, target_key(dst), 0, 0);
   load = MF_LOAD_CLEAR;
   memcpy(color, value->rgba, sizeof(color));
   return true;
}

static bool
try_clear(uint32_t conn, const struct mfws_surface *dst, const struct pectin_color *value)
{
   assert(conn == 47 && !locked);
   locked = true;
   attempts++;
   bool ok = reference ? reference_hardware(dst, value, replace_color, start_clear) :
      pectin_hardware_clear(&order, target_key(dst), dst, value, replace_color, start_clear);
   locked = false;
   return ok;
}

static bool
fallback_draw(uint32_t conn, const struct mfws_surface *dst, const struct pectin_quad *quad)
{
   assert(conn == 47 && !locked);
   fallbacks++;
   const struct pectin_color rgba = {{0, 0.5f, 1, 1}};
   const struct pectin_quad expected = pectin_full_quad(dst->width, dst->height, rgba, false);
   assert(!memcmp(quad, &expected, sizeof(*quad)));
   return true;
}

struct clear_result {
   uint32_t success, attempts, replacements, starts, fallbacks, finishes, active, clear, draws, hardware;
   float color[4];
};

static struct clear_result
run_clear(unsigned flags, bool original)
{
   reference = original;
   attempts = replacements = starts = fallbacks = finishes = 0;
   const float rgba[] = {-1, 0.5f, 2, 1};
   const struct mfws_surface dst = {
      .handle = 41, .va = 8192, .width = 64, .height = 32, .bpp = 4, .pitch = 512, .len = 16384,
      .fmt = flags & 1 ? MFWS_FMT_RG16U : flags & 2 ? MFWS_FMT_RGBA16F : MFWS_FMT_BGRA8,
   };
   const struct pectin_clear plan = plan_clear(&dst, rgba);
   open = (struct pectin_recording){.active = flags & 4, .target = target_key(&dst)};
   if (flags & 8)
      open.target.va++;
   open.progress.draws = !!(flags & 16);
   fail_begin = flags & 32;
   load = MF_LOAD_LOAD;
   memset(color, 0, sizeof(color));
   const struct pectin_ws_statistics before = pectin_ws_statistics();
   bool ok = reference ? reference_clear(&dst, plan, try_clear, fallback_draw) :
      pectin_clear_surface(47, &dst, plan, dst.width, dst.height, try_clear, fallback_draw);
   const struct pectin_ws_statistics after = pectin_ws_statistics();
   return (struct clear_result){
      ok, attempts, replacements, starts, fallbacks, finishes, open.active, load == MF_LOAD_CLEAR,
      after.draws - before.draws, after.hw_clears - before.hw_clears, {color[0], color[1], color[2], color[3]},
   };
}

static void
clear_paths(void)
{
   for (unsigned flags = 0; flags < 64; flags++) {
      const struct clear_result expected = run_clear(flags, true);
      const struct clear_result actual = run_clear(flags, false);
      assert(!memcmp(&expected, &actual, sizeof(expected)));
   }
   fail_begin = false;
}

static enum { SUCCESS, CLIPPED, LIMIT, NO_PIPE, EMPTY, ALLOC_FAILED, COPY_FAILED, ENCODE_FAILED } fault;
static unsigned selected, compiled, emitted, copied, encoded, destroyed, traced;
static struct mf_surface tiled;
static struct mf_render_pipeline pipe;

static void
select_target(void *ctx, bool track, bool blur, struct mfws_ref reads[2])
{
   assert(ctx == &draw && track && blur);
   selected++;
   reads[0] = (struct mfws_ref){.handle = draw.tex[0].handle};
}

static bool
crop(const struct mfws_draw *d, struct blur_region *region)
{
   assert(d == &draw);
   *region = (struct blur_region){24, 29, 43, 38, 20480};
   return true;
}

static uint64_t
keys(void *ctx, uint32_t *blocks, bool *unbounded)
{
   *blocks = 1;
   *unbounded = false;
   return 1ull << 47;
}

static const struct mf_render_pipeline *
compile(uint64_t key)
{
   compiled++;
   assert(key & (1ull << 47));
   assert(!!(key & (1ull << 46)) == !open.progress.draws);
   return fault == NO_PIPE ? NULL : &pipe;
}

static struct pectin_stream_buffers
streams(void)
{
   return (struct pectin_stream_buffers){&compact, &vertex, &params};
}

static struct mf_job job;

static bool
has_room(const struct mf_job *current, uint32_t bcl_bytes, uint32_t indirect_bytes)
{
   assert(open.active && current == &job && bcl_bytes == 1024 && indirect_bytes == 4096);
   return true;
}

static const struct pectin_draw_job draw_job = {
   .job = &job, .buffers = job.bos, .count = &job.bo_count, .foreign = &foreign.count,
   .second_store = &job.color1_store, .copy = &job.has_copy, .streams = streams, .has_room = has_room,
};

static uint32_t
emit(void *ctx, const struct pectin_raster *raster, const struct pectin_bound *textures,
     const struct pectin_selected *selected, uint32_t bytes, uint64_t key, struct mf_rect *clip)
{
   assert(ctx == &draw && textures->buffers[0]->handle == draw.tex[0].handle);
   assert(selected->vertex == &compact && key == (1ull << 47) && bytes == 2048);
   assert(clip->x1 == 64 && clip->y1 == 64 && raster->ntri == 2);
   clip->x1 = 48;
   emitted++;
   return fault == EMPTY ? 0 : 3;
}

static struct mf_bo previous = {.size = 1024}, replacement, *blur_bo;
static struct draw_params blur_params;
static struct mf_bo **blur_slot(void) { return &blur_bo; }

static void
release_blur(struct mf_device *device, struct mf_bo *bo)
{
   assert(bo == &previous);
}

static struct mf_bo *
create_blur(struct mf_device *device, uint32_t bytes, const char *name, bool need_map)
{
   assert(bytes == 20480 && !strcmp(name, "mfws_blur") && !need_map);
   copied++;
   replacement = (struct mf_bo){.size = bytes};
   return fault == ALLOC_FAILED ? NULL : &replacement;
}

static struct mf_surface *
prepare_blur(void *ctx, const struct pectin_bound *textures, struct blur_region region,
             uint32_t offset, struct mf_bo *bo, struct draw_params **out)
{
   assert(bo == &replacement && bo->no_sync && offset == region.y * 2048 + region.x * 8);
   *out = &blur_params;
   return &tiled;
}

static bool submit_blur(void *ctx) { return fault != COPY_FAILED; }

static const struct pectin_blur_ops blur = {
   .slot = blur_slot, .create = create_blur, .destroy = release_blur, .prepare = prepare_blur, .submit = submit_blur,
};

static bool
encode(void *ctx, const struct pectin_draw_plan *plan, const struct pectin_raster *raster,
       const struct pectin_bound *textures, const struct pectin_draw_bindings *bindings)
{
   assert(bindings->pipeline == &pipe && bindings->vertex == &compact);
   assert(bindings->width == 64 && bindings->height == 64 && bindings->clip.x1 == 48);
   assert(bindings->vertex_offset == open.progress.vb_used && bindings->count == 3);
   assert(bindings->textures[0] == textures->buffers[0] && !bindings->textures[1]);
   assert(bindings->tiled == (plan->tiled ? &tiled : NULL));
   encoded++;
   return fault != ENCODE_FAILED;
}

static void destroy(void *ctx) { assert(!open.active); destroyed++; }

static void
trace(void *ctx, struct mf_rect clip, struct blur_region region, bool is_tiled)
{
   assert(is_tiled && clip.x1 == 48 && region.w == 43 && open.progress.draws == 1);
   traced++;
}

static void
render_paths(void)
{
   const struct pectin_render_ops renderer = {
      .textures = &ops, .select_target = select_target, .raster = raster_plan, .settings = pipeline_settings,
      .crop = crop, .keys = keys, .pipeline = compile, .job = &draw_job, .emit = emit,
      .blur = &blur, .encode = encode, .destroy = destroy, .trace = trace,
   };
   stages = (struct stage_draw){.op = MFWS_OP_BLUR, .ntex = 1, .used = {true}, .fmt = {MFWS_FMT_RGBA16F_RAW}};
   draw = (struct mfws_draw){
      .dst = {.handle = 900, .width = 64, .height = 64},
      .tex = {{.handle = 6, .va = 4096, .len = 2048 * 256, .pitch = 2048, .height = 256, .width = 256,
               .fmt = MFWS_FMT_RGBA16F_RAW, .linear = 1, .normalized = 1, .gpu_clean = 1}},
      .op = MFWS_OP_BLUR, .blur_taps = 4, .blur_sym = 2, .strip = 1, .clip_y1 = 64,
   };
   queue = (struct pectin_flights){.slots.parked = -1};
   for (fault = SUCCESS; fault <= ENCODE_FAILED; fault++) {
      blur_bo = &previous;
      selected = compiled = emitted = copied = encoded = destroyed = traced = 0;
      open = (struct pectin_recording){0};
      draw.clip_x1 = fault == CLIPPED ? 0 : 64;
      draw.count = fault == LIMIT ? 4372 : 4;
      const struct pectin_ws_statistics before = pectin_ws_statistics();
      const struct pectin_binding_status result = pectin_render_draw(&renderer, &draw, &draw, &stages, target_key(&draw.dst));
      assert(selected == 1 && result.ready == (fault == SUCCESS || fault == CLIPPED || fault == EMPTY));
      assert(compiled == (fault != CLIPPED && fault != LIMIT));
      assert(emitted == (fault == SUCCESS || fault >= EMPTY));
      assert(copied == (fault == SUCCESS || fault >= ALLOC_FAILED));
      assert(encoded == (fault == SUCCESS || fault == ENCODE_FAILED));
      assert(destroyed == (fault == ENCODE_FAILED));
      assert(traced == (fault == SUCCESS));
      const char *reason = fault == NO_PIPE ? "pipe-compile" : fault == ALLOC_FAILED ? "blur-uif-alloc" :
                           fault == COPY_FAILED ? "blur-uif-copy" : NULL;
      assert(reason ? result.reason && !strcmp(result.reason, reason) : !result.reason);
      if (fault == SUCCESS) {
         assert(pectin_render_draw(&renderer, &draw, &draw, &stages, target_key(&draw.dst)).ready);
         assert(copied == 1 && encoded == 2 && traced == 1);
         assert(open.progress.vb_used == 240 && open.progress.param_used == 4096);
      }
      const struct pectin_ws_statistics after = pectin_ws_statistics();
      assert(after.draws - before.draws == (fault == SUCCESS ? 2 : 0));
   }
}

int
main(void)
{
   uploads_and_switches();
   source_generations();
   blur_copies();
   clear_paths();
   render_paths();
   puts("compositor texture binding, blur, draw and clear parity passed");
   return 0;
}
