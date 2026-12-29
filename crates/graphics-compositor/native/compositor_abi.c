/* Native storage and platform calls for the Rust compositor. Adapted from
 * graphics/compositor/mfws.c at b2f5a42. The original remains the scripted
 * comparison entry point. All pointers in pectin_ws_context are stationary. */
#include "mfws.h"
#include "batch.h"
#include "params.h"
#include "pool.h"
#include "render.h"
#include "rings.h"
#include "runtime.h"
#include "scanout.h"
#include "stage.h"
#include "validation.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "mfv3d.h"
#include "mfv3d_iokit.h"

#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static _Atomic bool g_inited;

static struct pectin_recovery g_recovery = {.next_pause = 1000000000ull};
static struct pectin_held_clear g_pclear;
static FILE *g_log;
static struct mf_iokit g_kio;
static struct mf_device g_dev;

struct batch {
   struct pectin_recording record;
   struct mfws_surface dst;
   struct mf_bo dst_bo;
   struct mf_bo twin_bo;                /* onepass: the BGRA copy of dst, RT1 or a second store of RT0 */
   struct mf_job job;
   struct pectin_foreign foreign;
   struct pectin_snapshot uploads[PECTIN_UPLOAD_SNAPSHOTS];
   char blur[80];  /* perf: the batch's first MFWS_OP_BLUR draw (taps, sym, source, area, reach) */
};
_Static_assert(sizeof(struct batch) == 8272 && _Alignof(struct batch) == 8 &&
               offsetof(struct batch, record) == 0 && offsetof(struct batch, dst) == 192 &&
               offsetof(struct batch, dst_bo) == 376 && offsetof(struct batch, twin_bo) == 448 &&
               offsetof(struct batch, job) == 520 && offsetof(struct batch, foreign) == 2680 &&
               offsetof(struct batch, uploads) == 5888 && offsetof(struct batch, blur) == 8192,
               "order_ffi.rs batch storage");
static struct batch g_batch;
static struct batch g_parked;
static struct drawn g_drawn[256];

struct sub_slot {
   struct mf_job_pool pool;
   struct mf_bo *blur_uif;  /* reused only after wait_slot_locked */
   struct mf_bo *vb, *params;
};
_Static_assert(sizeof(struct sub_slot) == 80 && _Alignof(struct sub_slot) == 8 &&
               offsetof(struct sub_slot, pool) == 0 && offsetof(struct sub_slot, blur_uif) == 56 &&
               offsetof(struct sub_slot, vb) == 64 && offsetof(struct sub_slot, params) == 72,
               "storage.rs submission slot");
static struct sub_slot g_slots[24];
_Static_assert(sizeof(g_slots) / sizeof(g_slots[0]) == sizeof(((struct pectin_flights *)0)->pending) / sizeof(bool),
               "submission slot count");
static struct pectin_flights g_queue = {.slots.parked = -1};
static struct pectin_upload_pool g_uploads;
static const struct pectin_stream_storage g_streams = {
   .current = &g_queue.slots.current, .slots = g_slots, .compact = g_uploads.compact,
};

static struct {
   struct pectin_snapshot snapshot;
   bool used_in_batch;
} g_big_cache;

void mfws_log(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
void
mfws_log(const char *fmt, ...)
{
   if (!g_log)
      return;
   va_list ap;
   va_start(ap, fmt);
   vfprintf(g_log, fmt, ap);
   va_end(ap);
   fputc('\n', g_log);
   fflush(g_log);
}

static uint64_t
now_us(void)
{
   struct timespec ts;
   clock_gettime(CLOCK_MONOTONIC, &ts);
   return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static uint8_t
gpu_environment(void)
{
   const char *value = getenv("PECTIN_WS_GPU");
   return value ? (uint8_t)value[0] : 0;
}

static void
lock_compositor(void)
{
   pthread_mutex_lock(&g_lock);
}

static void
unlock_compositor(void)
{
   pthread_mutex_unlock(&g_lock);
}

static const struct pectin_session g_session = {
   .lock = lock_compositor, .unlock = unlock_compositor,
   .environment = gpu_environment, .recovery = &g_recovery,
};

static FILE *
open_log(uint32_t conn)
{
   g_log = fopen("/private/tmp/mfws.log", "a");
   mfws_log("mfws: init (conn 0x%x)", conn);
   return g_log;
}

static void
backend_log(const char *path)
{
   g_log = path ? fopen(path, "w") : NULL;
}

/* Startup calls this only after the IOKit client is initialized. */
bool
pectin_ws_client_info(uint32_t *version, uint32_t *qpus)
{
   *version = g_kio.info.ver;
   *qpus = g_kio.info.total_qpus;
   return g_kio.has_v2;
}

void
pectin_ws_log_line(const char *line)
{
   mfws_log("%s", line);
}

static const struct pectin_setup g_setup = {
   .device = &g_dev, .client = &g_kio, .initialized = &g_inited, .slots = &g_queue.slots,
   .open_log = open_log, .backend_log = backend_log,
   .streams = &g_streams,
};

static void
read_switches(uint8_t *bytes, size_t capacity)
{
   FILE *file = fopen("/private/tmp/pectin_off", "r");
   if (file) {
      (void)fread(bytes, 1, capacity, file);
      fclose(file);
   }
}

static struct pectin_switches g_switches;

static const struct pectin_order g_order;

/* ---- shaders ---------------------------------------------------------------- */

static nir_def *
ubo_load(nir_builder *b, unsigned ncomp, unsigned index, nir_def *off)
{
   return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, (int)index), off, .align_mul = 4, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

static uint32_t g_cprogs[31]; /* opcode lists seen, under g_lock */

#include "pipeline.h"

#include "color_nir.h"

static nir_shader *
vertex_shader(pectin_vertex_emitter emit)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(&g_dev), "mfws_vs");
   emit(color_builder(&b));
   return b.shader;
}

static nir_shader *
fragment_shader(uint64_t key, pectin_fragment_emitter emit)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_fs");
   emit(color_builder(&b), key, g_cprogs);
   return b.shader;
}

/* The locked cache owns the same slot in both arrays for the life of the device. */
static struct pectin_pipeline_slot g_pipe_slots[PECTIN_PIPELINE_SLOTS];
static struct mf_render_pipeline g_pipes[PECTIN_PIPELINE_SLOTS];
_Static_assert(sizeof(struct mf_render_pipeline) == 256 && _Alignof(struct mf_render_pipeline) == 8,
               "native pipeline array stride");

static const struct pectin_pipelines g_pipelines = {
   .programs = &g_cprogs, .slots = &g_pipe_slots, .device = &g_dev, .pipelines = g_pipes,
   .vertex = vertex_shader, .fragment = fragment_shader, .now_us = now_us,
};

/* ---- batches ---------------------------------------------------------------- */

/* Display completion can update the diagnostic while drawing holds g_lock. */
uint32_t
pectin_ws_last_kr(const struct mf_iokit *client)
{
   return __atomic_load_n(&client->last_kr, __ATOMIC_RELAXED);
}

static const struct pectin_wait_ops g_wait = {
   .queue = &g_queue, .parts = &g_batch.record.parts,
   .now_us = now_us, .order = &g_order, .drawn = g_drawn, .recovery = &g_recovery,
   .client = &g_kio,
};

static struct mfws_surface g_clear_dst; /* native surface for replay while g_pclear.active */

static void
trace_access(uint32_t dst, bool reads_dst, bool samples_target, bool untouched)
{
   mf_perf_trace("B%u/w%d/r%d/a%d", dst, reads_dst, samples_target, untouched);
}

/* Rust mixes initialized picture fields directly. Uploaded texels, unused
 * vertex attributes and reserved program tails may be unwritten. Keep the
 * native byte operation here for those mappings. */
static uint64_t
hash_bytes(uint64_t h, const void *data, size_t n)
{
   const uint8_t *p = data;
   while (n) {
      uint64_t w = 0;
      const size_t take = n < 8 ? n : 8;
      memcpy(&w, p, take);
      const unsigned __int128 m = (unsigned __int128)(h ^ w ^ 0x9e3779b97f4a7c15u) * 0xd6e8feb86659fd93u;
      h = (uint64_t)m ^ (uint64_t)(m >> 64) ^ (h << 23 | h >> 41);
      p += take;
      n -= take;
   }
   return h ? h : 1;
}

static void
trace_picture(bool same)
{
   const struct mfws_surface *t = &g_batch.dst;
   mf_perf_trace("%c%ux%u/h%u/d%u", same ? 'E' : 'e', t->width, t->height, t->handle, g_batch.record.progress.draws);
}

static struct pectin_history g_synced;

static void
trace_submission(int idx, uint64_t elapsed_us, int load, uint64_t render_px, bool used_big)
{
   const struct pectin_flight *sl = &g_queue.jobs[idx];
   mf_perf_trace("J%ux%u/h%u/d%u/L%d/r%llu/o%x/t%u/k%u/u%u%s/s%u%c%s:%llu", sl->width, sl->height,
                 sl->target.handle, sl->draws, load, (unsigned long long)render_px, sl->ops,
                 sl->textures, sl->texture_kib, sl->upload_kib, used_big ? "B" : "", sl->sync_kib,
                 sl->user_sync ? 'U' : 'K', g_batch.blur, (unsigned long long)elapsed_us);
}

static const struct pectin_finish g_finish = {
   .waits = &g_wait, .client = &g_dev.backend, .sources = &g_batch.foreign, .synced = &g_synced,
   .target = &g_batch.dst_bo, .twin = &g_batch.twin_bo.handle, .mix = hash_bytes,
   .trace_picture = trace_picture, .uploads = &g_uploads,
   .streams = &g_streams,
   .job = &g_batch.job, .device = &g_dev, .job_failed = &g_batch.job.failed,
   .trace = trace_submission,
};

static const struct pectin_pool g_pool;
static const struct pectin_order g_order = {
   .queue = &g_queue, .held = &g_pclear,
   .cache = &g_big_cache.used_in_batch, .load = &g_batch.job.load, .color = &g_batch.job.clear_color,
   .switches = &g_switches, .read = PECTIN_GRAPHICS_DIAGNOSTICS ? read_switches : NULL,
   .open = &g_batch, .parked = &g_parked, .trace = trace_access,
   .pool = &g_pool, .finish = &g_finish,
};

static struct pectin_displays g_twins; /* onepass, under g_lock */

static const struct pectin_pool g_pool = {
   .order = &g_order, .displays = &g_twins,
   .held = &g_clear_dst, .saved = &g_batch.dst, .streams = &g_streams,
   .dst = &g_batch.dst_bo, .twin = &g_batch.twin_bo, .foreign_count = &g_batch.foreign.count, .blur = g_batch.blur,
};

static const struct pectin_upload_ops g_allocator = {.device = &g_dev};

static const struct pectin_texture_ops g_textures = {
   .order = &g_order, .foreign = &g_batch.foreign, .synced = &g_synced, .uploads = g_batch.uploads,
   .cache = &g_big_cache.snapshot, .pool = &g_uploads, .allocator = &g_allocator,
};

static void
log_decline(uint32_t number, const char *why, const struct mfws_draw *d)
{
   mfws_log("mfws: declined #%u (%s): fs=%d op=%d in=[%d,%d] dst=%ux%u fmt=%d h=%u len=%u "
            "t0=%ux%u fmt=%d h=%u cpu=%d len=%u t1=%ux%u fmt=%d h=%u cpu=%d",
            number, why, d->fs, d->op, d->in[0], d->in[1],
            d->dst.width, d->dst.height, d->dst.fmt, d->dst.handle, d->dst.len,
            d->tex[0].width, d->tex[0].height, d->tex[0].fmt, d->tex[0].handle, d->tex[0].cpu != NULL, d->tex[0].len,
            d->tex[1].width, d->tex[1].height, d->tex[1].fmt, d->tex[1].handle, d->tex[1].cpu != NULL);
}

#include "geometry.h"

static const struct pectin_draw_job g_draw_job = {
   .job = &g_batch.job, .buffers = g_batch.job.bos, .count = &g_batch.job.bo_count,
   .foreign = &g_batch.foreign.count, .second_store = &g_batch.job.color1_store, .copy = &g_batch.job.has_copy,
   .streams = &g_streams,
};

static const struct pectin_blur_ops g_blur = {
   .device = &g_dev,
   .streams = &g_streams,
};

static void
trace_blur(const struct mfws_draw *d, struct mf_rect clip, struct blur_region crop, bool tiled, int reach)
{
   const struct mfws_surface *s = &d->tex[0];
   snprintf(g_batch.blur, sizeof(g_batch.blur), "/b%dx%d:%ux%u:%dx%d:%d/%c%ux%u-g%u-l%u-f%u",
            d->blur_taps, d->blur_sym, s->width, s->height, clip.x1 - clip.x0, clip.y1 - clip.y0,
            reach, tiled ? 'T' : 'R', crop.w, crop.h, (unsigned)s->gpu_clean,
            (unsigned)s->linear, (unsigned)s->fmt);
}

static struct mf_rect g_touch[512], g_full[256]; /* under g_lock */

static const struct pectin_render_ops g_render = {
   .textures = &g_textures, .job = &g_draw_job,
   .blur = &g_blur,
   .pipelines = &g_pipelines, .touch = &g_touch, .full = &g_full,
   .trace = trace_blur,
};

static const struct pectin_draw_ops g_draw = {
   .setup = &g_setup, .render = &g_render, .log = log_decline, .session = &g_session,
};

static const struct pectin_scanout_ops g_scanout = {
   .order = &g_order, .displays = &g_twins, .job = &g_draw_job,
   .pipelines = &g_pipelines, .twin = &g_batch.twin_bo, .second = &g_batch.job.color1_out,
};

const struct pectin_context pectin_ws_context = {
   .draw = &g_draw, .pool = &g_pool, .scanout = &g_scanout,
};

/* Wait without g_lock. Return this job's fault directly, since another
 * completion can overwrite the shared diagnostic before we read it. */
extern bool pectin_v3d_wait_job(struct mf_iokit *client, uint64_t seq, uint32_t *fault);

int
mfws_wait_job(uint64_t seq, uint32_t *fault)
{
   return pectin_v3d_wait_job(g_dev.backend, seq, fault);
}

void
mfws_flush(void)
{
   pectin_flush(&pectin_ws_context, (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)));
}

/* Switch word in pectin_off: "clearkeep" makes this an ordinary mfws_flush again. */
void
mfws_flush_for(const uint32_t *handles, unsigned n)
{
   const uintptr_t caller = (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0));
   if (!pectin_try_flush_for(&pectin_ws_context, caller, handles, n, PECTIN_GRAPHICS_DIAGNOSTICS))
      mfws_flush();
}

const char *
mfws_stats(void)
{
   static struct pectin_ws_report text;
   text = pectin_ws_statistics();
   return text.bytes;
}
