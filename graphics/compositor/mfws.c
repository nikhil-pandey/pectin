/* mfws.c - see mfws.h. */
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

#include <math.h>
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

#define VB_SIZE (512u << 10)        /* vertex ring per batch (13k verts; keeps cache sync small) */
#define PARAM_SIZE (148u << 10)     /* per-draw texture parameters (148 draws/batch) */
#define UPLOAD_SM_SIZE (1u << 20)   /* whole small draws or individual small inputs */
#define UPLOAD_LG_SIZE (10u << 20)  /* staging ring for large CPU-only textures (<= 10 MiB) */
#define BIG_CACHE_MAX (64u << 20)   /* persistent cached BO for >10 MiB CPU textures (4K wallpaper / SAT) */
#define MAX_FOREIGN 40              /* textures + target per batch (job limit is 64 BOs) */
#define NSUB 24                     /* submission slots: jobs the GPU may be behind before the CPU waits.
                                     * With the passes of mfcs.c they fit the kernel's job queue. */
#define NLARGE 8                    /* large upload buffers, shared by the slots */

/* ---- state ------------------------------------------------------------------ */

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool g_inited;
#else
static _Atomic bool g_inited;
#endif

/* The kernel resets the GPU after a failed job and goes on, so one failure costs one job. Several in a row turn the
 * GPU path off for a while, longer each time, until jobs work again.
 * Unlike Apple: the CPU draws meanwhile. Apple's window server only redraws the screen after a failed job. */
static struct pectin_recovery g_recovery = {.next_pause = 1000000000ull};
static struct pectin_held_clear g_pclear;
static FILE *g_log;
static struct mf_iokit g_kio;
static struct mf_device g_dev;

struct batch {
   struct pectin_recording record;
   struct mfws_surface dst;
   struct mf_bo dst_bo;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct mf_surface surf;
#endif
   struct mf_bo twin_bo;                /* onepass: the BGRA copy of dst, RT1 or a second store of RT0 */
   struct mf_job job;
   struct pectin_foreign foreign;
   struct pectin_snapshot uploads[PECTIN_UPLOAD_SNAPSHOTS];
   char blur[80];  /* perf: the batch's first MFWS_OP_BLUR draw (taps, sym, source, area, reach) */
};
#ifndef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct batch) == 8272 && _Alignof(struct batch) == 8 &&
               offsetof(struct batch, record) == 0 && offsetof(struct batch, dst) == 192 &&
               offsetof(struct batch, dst_bo) == 376 && offsetof(struct batch, twin_bo) == 448 &&
               offsetof(struct batch, job) == 520 && offsetof(struct batch, foreign) == 2680 &&
               offsetof(struct batch, uploads) == 5888 && offsetof(struct batch, blur) == 8192,
               "order_ffi.rs batch storage");
#endif
static struct batch g_batch;
/* The large target's batch while the desktop draws small pictures on the side: they are submitted first, and the
 * large one goes on afterwards instead of loading and storing its tiles again. Active only while it is set aside.
 * Its job points into g_batch, so it must move back there before it is used. */
static struct batch g_parked;
/* What the compositor last drew into a small image. QuartzCore renders its labels and icons again for every picture,
 * mostly with the same result. An identical batch is dropped while nobody else has written the image. */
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
static struct sub_slot g_slots[NSUB];
_Static_assert(NSUB == 24, "submission.rs queue length");
static struct pectin_flights g_queue = {.slots.parked = -1};
static struct pectin_upload_pool g_uploads;
_Static_assert(NLARGE == 8 && MAX_FOREIGN == 40, "storage.rs capacities");

// Cache maintenance operates on whole buffer objects. Pack the beginning
// of each stream into one page owned by the submission slot. Later records
// keep their logical offsets in the full-size buffers, so previously encoded
// commands keep pointing at immutable data until the slot retires.
enum {
   COMPACT_BYTES = 16 * 1024,
};

/* These allocation sizes are also used by rings.rs. */
_Static_assert(COMPACT_BYTES == 16384 && VB_SIZE == 524288 && PARAM_SIZE == 151552 && PARAM_STRIDE == 1024 &&
               UPLOAD_SM_SIZE == 1048576 && UPLOAD_LG_SIZE == 10485760 && BIG_CACHE_MAX == 67108864 &&
               MAX_FOREIGN == 40, "draw ring capacities");

#if 0 /* Retain the original encoding inputs with encode_batch below. */
static struct pectin_usage
ring_usage(void)
{
   const struct pectin_recording *r = &g_batch.record;
   return (struct pectin_usage){r->progress.vb_used, r->progress.param_used, r->small, r->large};
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_stream_buffers
stream_buffers(void)
{
   const int i = g_queue.slots.current;
   return (struct pectin_stream_buffers){g_uploads.compact[i], g_slots[i].vb, g_slots[i].params};
}
#else
static const struct pectin_stream_storage g_streams = {
   .current = &g_queue.slots.current, .slots = g_slots, .compact = g_uploads.compact,
};
#endif

static struct {
   struct pectin_snapshot snapshot;
   bool used_in_batch;
} g_big_cache;

static void
logf_(const char *fmt, ...)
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

/* for the stand-in glue (statistics) */
void mfws_log(const char *fmt, ...);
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

static void
log_resume(void)
{
   logf_("mfws: GPU path on again");
}

static const struct pectin_session g_session = {
   .lock = lock_compositor, .unlock = unlock_compositor,
   .environment = gpu_environment, .resumed = log_resume, .recovery = &g_recovery,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .clock = mf_perf_now_ns,
#endif
};

int
mfws_enabled(void)
{
#if 0 /* Retain the previous pause and recovery sequence for upstream changes. */
#ifdef PECTIN_COMPOSITOR_COMPARISON
   const uint32_t path = pectin_ws_probe(gpu_environment, mf_perf_now_ns);
#else
   const uint32_t path = pectin_ws_probe(gpu_environment);
#endif
   if (path != PECTIN_WS_CHECK_RESUME)
      return path == PECTIN_WS_ON;
   pthread_mutex_lock(&g_lock);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (pectin_ws_resume(&g_recovery, mf_perf_now_ns))
#else
   if (pectin_ws_resume(&g_recovery))
#endif
      logf_("mfws: GPU path on again");
   pthread_mutex_unlock(&g_lock);
   return !pectin_ws_dead();
#else
   return pectin_ws_enabled(&g_session);
#endif
}

#if 0 /* Retain the original allocation and cache setup for upstream changes. */
static bool
init_slot(int i)
{
   g_uploads.compact[i] = mf_bo_create(&g_dev, COMPACT_BYTES, "draw_streams");
   g_slots[i].vb = mf_bo_create(&g_dev, VB_SIZE, "mfws_vb");
   g_slots[i].params = mf_bo_create(&g_dev, PARAM_SIZE, "mfws_params");
   return g_uploads.compact[i] && g_slots[i].vb && g_slots[i].params;
}

static bool
user_cache(struct mf_device *dev, const char *directory)
{
   (void)directory;
   logf_("mfws: disk cache %s", mf_device_use_user_cache(dev) ? "enabled" : "unavailable");
   return true;
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_setup_streams
setup_streams(int i)
{
   return (struct pectin_setup_streams){&g_uploads.compact[i], &g_slots[i].vb, &g_slots[i].params};
}
#endif

static FILE *
open_log(uint32_t conn)
{
   g_log = fopen("/private/tmp/mfws.log", "a");
   logf_("mfws: init (conn 0x%x)", conn);
   return g_log;
}

static void
backend_log(const char *path)
{
   g_log = path ? fopen(path, "w") : NULL;
}

static void
log_cache(bool enabled)
{
   logf_("mfws: disk cache %s", enabled ? "enabled" : "unavailable");
}

static void
log_setup(uint32_t status)
{
   if (status == PECTIN_WS_DEVICE_FAILED)
      logf_("mfws: device init failed - GPU path off");
   else if (status == PECTIN_WS_BUFFERS_FAILED)
      logf_("mfws: BO allocation failed - GPU path off");
   else
      logf_("mfws: ready, V3D %u.%u, %u QPUs, uAPI %s", g_kio.info.ver / 10, g_kio.info.ver % 10,
            g_kio.info.total_qpus, g_kio.has_v2 ? "v2-async" : "v1-sync");
}

#if 0 /* Rust initializes the device before the first clear or draw. */
static bool
init_locked(uint32_t conn)
{
   if (g_inited)
      return !pectin_ws_dead();
   g_inited = true;
   g_log = fopen("/private/tmp/mfws.log", "a");
   logf_("mfws: init (conn 0x%x)", conn);
   const bool attached = mf_iokit_attach(&g_kio, conn, g_log);
   const struct pectin_setup setup = {&g_dev, user_cache, init_slot, log_setup};
   return pectin_ws_initialize(setup, &g_queue.slots, attached, &mf_iokit_ops, &g_kio, NULL);
}

static bool
test_cache(struct mf_device *dev, const char *directory)
{
   return !directory || mf_device_set_shader_cache_dir(dev, directory);
}
#endif

static const struct pectin_setup g_setup = {
   .device = &g_dev, .client = &g_kio, .initialized = &g_inited, .slots = &g_queue.slots,
   .open_log = open_log, .backend_log = backend_log, .cache = log_cache,
   .report = log_setup,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .streams = setup_streams,
#else
   .streams = &g_streams,
#endif
};

#ifndef PECTIN_COMPOSITOR_COMPARISON
static const struct pectin_context g_context;
#endif

/* Tests: use any libmfv3d backend instead of attaching to a connection. */
int mfws_init_backend(const struct mf_backend_ops *ops, void *backend, const char *log_path, const char *cache_dir);
int
mfws_init_backend(const struct mf_backend_ops *ops, void *backend, const char *log_path, const char *cache_dir)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
#if 0 /* Previous replacement-backend sequence. */
   g_inited = true;
   pectin_ws_force_backend();
   g_log = log_path ? fopen(log_path, "w") : NULL;
   const struct pectin_setup setup = {&g_dev, test_cache, init_slot, NULL};
   const bool ok = pectin_ws_initialize(setup, &g_queue.slots, true, ops, backend, cache_dir);
#else
   const bool ok = pectin_ws_install_backend(&g_setup, ops, backend, log_path, cache_dir);
#endif
   pthread_mutex_unlock(&g_lock);
   return ok;
#else
   return pectin_ws_install_backend(&g_context, ops, backend, log_path, cache_dir);
#endif
}

/* Runtime switches: whole words in /private/tmp/pectin_off (the file the plug-in's own switches
 * use), read again at most every half second. Each word turns one optimization off:
 *   tilecover  a pass that loads its target loads and stores its draws' whole bounding box again
 *   videofilter  a film's texels each read their own luma and chroma again
 *   onepass    the display's BGRA copy is made by a second job again
 *   tilecopy   that second job draws the copy with a shader again
 *   clearfold  a clear-only job is submitted on its own again instead of becoming the next pass's clear
 *   synctrack  a CPU-written texture is cache-synced for every job that samples it again */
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

#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool
mfws_off(const char *word)
{
   if (!PECTIN_GRAPHICS_DIAGNOSTICS)
      return false;
   return pectin_ws_off(&g_switches, mf_perf_now_ns(), word, read_switches);
}
#endif

static const struct pectin_order g_order;

static void
report_failure(const char *why, struct pectin_ws_failure failure)
{
   if (!failure.seconds) {
      logf_("mfws: %s (failure #%llu, continuing after GPU reset)", why, (unsigned long long)failure.number);
      return;
   }
   logf_("mfws: %s (failure #%llu) - GPU path off for %llu s", why, (unsigned long long)failure.number,
         (unsigned long long)failure.seconds);
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
go_dead(const char *why)
{
   report_failure(why, pectin_ws_failed_job(&g_order, g_drawn, &g_recovery));
}
#endif

/* ---- shaders ---------------------------------------------------------------- */

static nir_def *
ubo_load(nir_builder *b, unsigned ncomp, unsigned index, nir_def *off)
{
   return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, (int)index), off, .align_mul = 4, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

/* Pipeline fields used by the native compiler and draw adapters. */
#define KEY_ONEPASS (1ull << 60) /* the whole key of the pipeline that copies RT0 to RT1 */
static uint32_t g_cprogs[31]; /* opcode lists seen, under g_lock */

#include "pipeline.h"

#include "color_nir.h"

#ifdef PECTIN_COMPOSITOR_COMPARISON
static inline nir_shader *
build_vs(void)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(&g_dev), "mfws_vs");
   pectin_build_vertex(color_builder(&b));
   return b.shader;
}

static inline nir_shader *
build_fs(uint64_t key)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_fs");
   pectin_build_fragment(color_builder(&b), key, g_cprogs);
   return b.shader;
}
#endif

#if 0 /* Retained native emitter adapters. Rust builds both stages directly. */
typedef void (*pectin_vertex_emitter)(struct pectin_color_builder);
typedef void (*pectin_fragment_emitter)(struct pectin_color_builder, uint64_t key, const uint32_t programs[31]);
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
#endif

/* The locked cache owns the same slot in both arrays for the life of the device. */
static struct pectin_pipeline_slot g_pipe_slots[PECTIN_PIPELINE_SLOTS];
static struct mf_render_pipeline g_pipes[PECTIN_PIPELINE_SLOTS];
_Static_assert(sizeof(struct mf_render_pipeline) == 256 && _Alignof(struct mf_render_pipeline) == 8,
               "native pipeline array stride");

#if 0 /* Retain the previous compiler and cache calls for upstream changes. */
static bool
compile_pipe(uint32_t slot, uint64_t key, struct pectin_compile_plan plan)
{
   struct mf_render_pipeline *p = &g_pipes[slot];
   const uint64_t t0 = now_us();
   nir_shader *vs = build_vs();
   nir_shader *fs = build_fs(key);
   bool ok;
   switch (plan.target) {
   case PECTIN_PIPE_ONEPASS: {
      /* RT1 as RGBA16F: write the same 16-bit floats as the copy job. The tile buffer makes them 8 bit. */
      static const enum mf_format both[2] = { MF_FORMAT_RGBA16F, MF_FORMAT_RGBA16F };
      ok = mf_pipeline_compile_targets(&g_dev, vs, fs, 3, plan.components, both, 2, 0, p, NULL);
      break;
   }
   case PECTIN_PIPE_XR10_2P:
      ok = mf_pipeline_compile_xr10_2p(&g_dev, vs, fs, 3, plan.components, p, NULL);
      break;
   case PECTIN_PIPE_XR10:
      ok = mf_pipeline_compile_uint(&g_dev, vs, fs, 3, plan.components, p, NULL);
      break;
   case PECTIN_PIPE_COLOR:
   case PECTIN_PIPE_BLEND:
      ok = mf_pipeline_compile(&g_dev, vs, fs, 3, plan.components, false, plan.target == PECTIN_PIPE_BLEND, p, NULL);
      break;
   default:
      abort();
   }
   logf_("mfws: pipeline 0x%010llx %s (%llu us, fs %u QPU instructions)", (unsigned long long)key,
         ok ? "compiled" : "FAILED", (unsigned long long)(now_us() - t0), ok ? p->fs.qpu_count : 0);
   return ok;
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
static const struct mf_render_pipeline *
get_pipe(uint64_t key)
{
   const uint32_t slot = pectin_cached_pipeline(g_pipe_slots, key, compile_pipe);
   return slot < PECTIN_PIPELINE_SLOTS ? &g_pipes[slot] : NULL;
}
#else
static const struct mf_render_pipeline *
pipeline_at(uint32_t slot)
{
   return &g_pipes[slot];
}

static const struct pectin_pipelines g_pipelines = {
   .programs = &g_cprogs, .slots = &g_pipe_slots, .compile = compile_pipe, .at = pipeline_at,
};
#endif
#endif

static void
log_pipeline(uint64_t key, bool ok, uint64_t elapsed_us, uint32_t instructions)
{
   logf_("mfws: pipeline 0x%010llx %s (%llu us, fs %u QPU instructions)", (unsigned long long)key,
         ok ? "compiled" : "FAILED", (unsigned long long)elapsed_us, instructions);
}

static const struct pectin_pipelines g_pipelines = {
   .programs = &g_cprogs, .slots = &g_pipe_slots, .device = &g_dev, .pipelines = g_pipes,
   .begin = begin_color_shader, .now_us = now_us, .report = log_pipeline,
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static const struct mf_render_pipeline *
get_pipe(uint64_t key)
{
   return pectin_pipeline_lookup(&g_pipelines, key);
}
#endif

/* ---- batches ---------------------------------------------------------------- */

#ifdef PECTIN_COMPOSITOR_COMPARISON
static inline bool
has_async_v2(void)
{
   return g_dev.ops == &mf_iokit_ops && ((struct mf_iokit *)g_dev.backend)->has_v2;
}
#endif

/* Display completion can update the diagnostic while drawing holds g_lock. */
static uint32_t
mfws_last_kr(const struct mf_iokit *client)
{
   return __atomic_load_n(&client->last_kr, __ATOMIC_RELAXED);
}

static void
describe_wait(int idx, char *why, size_t size)
{
   const struct pectin_flight *sl = &g_queue.jobs[idx];
   snprintf(why, size, "WAIT_SEQNO failed (kr 0x%x, %u draws, target %ux%u)", mfws_last_kr(g_dev.backend),
            sl->draws, sl->width, sl->height);
}

static const struct pectin_wait_ops g_wait = {
   .queue = &g_queue, .parts = &g_batch.record.parts,
   .now_us = now_us, .order = &g_order, .drawn = g_drawn, .recovery = &g_recovery,
   .report = report_failure, .describe_wait = describe_wait,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .now_ns = mf_perf_now_ns,
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
wait_slot_locked(int idx)
{
   pectin_wait_slot(&g_wait, g_dev.backend, idx);
}

static void
wait_all_locked(void)
{
   pectin_wait_all(&g_wait, g_dev.backend, false);
}
#endif

/* ---- clearfold: a clear-only job becomes the clear of the next pass on its target ----
 * WindowServer clears an offscreen target, renders something else, then draws into the cleared target
 * (load). Submitted as is, the clear is a job of its own (~0.3 ms each, 3 per frame under load). Clear
 * then draws is what a pass with load action CLEAR does, so the clear is held back and the next pass
 * on the same surface begins with it. It is submitted on its own before anything else can see the
 * target: a draw that samples the BO or targets another part of it, a flush (every CPU access, compute
 * dispatch, present and texture release goes through mfws_flush), or a second held clear. */
static struct mfws_surface g_clear_dst; /* native surface for replay while g_pclear.active */

#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool begin_locked(const struct mfws_surface *dst, const float clear[4]);

static bool
held_surface(const struct mfws_surface *dst)
{
   return g_pclear.active && same_surface(dst, &g_clear_dst);
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
copy_job(bool restoring)
{
   if (restoring)
      g_batch = g_parked;
   else
      g_parked = g_batch;
}

static void
save_clear(void)
{
   g_clear_dst = g_batch.dst;
   mf_job_destroy(&g_batch.job);
}

static bool
begin_held_clear(void)
{
   return begin_locked(&g_clear_dst, g_pclear.color);
}
#endif

static struct mfws_ref
ref_of(const struct mfws_surface *s)
{
   return (struct mfws_ref){ s->handle, s->surface_id };
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
/* The pixels of an image that a draw reads. Unknown: the whole image. */
struct read_area {
   const struct mfws_surface *of;
   struct mf_rect rect;
};

static bool
job_touches(const void *batch, const void *rect)
{
   const struct batch *b = batch;
   return mf_job_touches(&b->job, rect);
}
#endif

static void
trace_access(uint32_t dst, bool reads_dst, bool samples_target, bool untouched)
{
   mf_perf_trace("B%u/w%d/r%d/a%d", dst, reads_dst, samples_target, untouched);
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
/* A parked job, when present, is the only one that can let this work pass.
 * BO addresses embedded in it still refer to g_batch. The order controller
 * finishes its read queries before either native job can move. */
static void
switch_target_locked(const struct mfws_surface *dst, struct mfws_ref target, uint64_t pixels,
                     const struct mfws_ref *reads, uint32_t n, const struct read_area *area)
{
   const struct pectin_batch state = {
      .parked = g_parked.record.active, .active = g_batch.record.active,
      .draws = g_batch.record.progress.draws != 0, .failed = g_batch.job.failed,
      .second_store = g_batch.job.color1_store, .copy = g_batch.job.has_copy,
      .large_cache = g_big_cache.used_in_batch, .large_upload = g_batch.record.large != 0,
   };
   const struct batch *b = state.parked ? &g_parked : &g_batch;
   struct pectin_job_view view = {
      .home = &g_batch, .batch = b, .size = sizeof(*b), .buffers = b->job.bos, .count = b->job.bo_count,
      .twin = b->twin_bo.handle, .target = ref_of(&b->dst), .dst = target, .reads = reads, .nreads = n,
      .touches = job_touches, .tracing = mf_perf_tracing,
      .trace = trace_access,
   };
   if (area && area->of) {
      const struct mfws_surface *s = area->of;
      view.raster = (struct pectin_read_raster){s->handle, s->va, s->bo_offset, s->width, s->height, s->pitch};
      view.rect = &area->rect;
   }
   const struct pectin_target_key key = dst ? target_key(dst) : (struct pectin_target_key){0};
   pectin_order_switch(&g_order, dst ? &key : NULL, state, pixels, &view);
}
#endif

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

#if 0 /* Retain the original picture comparison for upstream changes. */
/* Whether the target already shows what the closing batch draws. Otherwise notes that it will. */
static bool
same_picture_locked(void)
{
   const struct mfws_surface *t = &g_batch.dst;
   const bool same = pectin_remember_picture(&g_batch.record, g_drawn, g_batch.job.clear_color, hash_bytes);
   if (mf_perf_tracing())
      mf_perf_trace("%c%ux%u/h%u/d%u", same ? 'E' : 'e', t->width, t->height, t->handle, g_batch.record.progress.draws);
   return same;
}
#endif

static void
trace_picture(bool same)
{
   const struct mfws_surface *t = &g_batch.dst;
   mf_perf_trace("%c%ux%u/h%u/d%u", same ? 'E' : 'e', t->width, t->height, t->handle, g_batch.record.progress.draws);
}

#if 0 /* Retain the original stream accounting for upstream changes. */
/* The command list borrows slot storage until the GPU finishes. The native
 * recording job can be destroyed immediately after the encoding attempt. */
struct batch_dispatch {
   struct mf_submit_cl sub;
   uint64_t render_px;
   int load;
   bool used_big;
};

static bool
encode_batch(void *context)
{
   struct batch_dispatch *job = context;
   const struct mf_job *jb = &g_batch.job;
   const uint64_t target_px = (uint64_t)jb->width * jb->height;
   const uint64_t render_px = mf_job_render_px(jb);
   const int job_load = (int)jb->load;
   mf_perf_record_job(target_px, render_px, job_load);
   const int i = g_queue.slots.current;
   mf_bo_wrote(g_uploads.compact[i], pectin_compact_used(ring_usage()));
   mf_bo_wrote(g_slots[i].vb, g_batch.record.progress.vb_used);
   mf_bo_wrote(g_slots[i].params, g_batch.record.progress.param_used);
   mf_bo_wrote(g_uploads.small[i], g_batch.record.small);
   mf_bo_wrote(g_uploads.large.slots[i], g_batch.record.large);
   job->render_px = render_px;
   job->load = job_load;
   return mf_job_end(&g_batch.job, &job->sub);
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
destroy_recording(void *context)
{
   (void)context;
   mf_job_destroy(&g_batch.job);
}

#endif

#if 0 /* Kept for upstream changes. Rust now submits the recording directly. */
static bool
submit_commands(const struct mf_submit_cl *commands)
{
   return g_dev.ops->submit_cl(g_dev.backend, commands);
}

#endif

static void
describe_submission(uint32_t fault, char *why, size_t size)
{
   if (fault == PECTIN_OVERFLOW) {
      snprintf(why, size, "job encoding overflowed");
      return;
   }
   const bool async = fault == PECTIN_FAILED_ASYNC;
   snprintf(why, size, "%s failed (kr 0x%x, %u draws, target %ux%u)",
            async ? "SUBMIT_CL2" : "SUBMIT_CL", mfws_last_kr(async ? g_dev.backend : &g_kio),
            g_batch.record.progress.draws, g_batch.dst.width, g_batch.dst.height);
}

/* ---- synctrack: textures already cache-synced at their current content ----
 * A texture the CPU wrote is not GPU-clean (gpu_clean = 0) until the GPU writes it, so every job that
 * samples it cache-synced (cleaned) the whole BO again: the desktop picture, 14-15 MB, once per frame.
 * One clean after the last CPU write is enough. A successful submit cleans each BO it does not mark
 * no_sync (userspace pre-sync, or the kernel's K_V2_FLAG_CACHE_SYNC), so record (handle, va, gen) then;
 * a later sample of the same BO at the same generation needs no sync. Any CPU write or IOSurface seed
 * change gives the texture a new generation (rv_tex_mark_cpu_wrote / rv_tex_refresh_iosurf), and a
 * freshly imported BO has a new handle, so neither can match a stale entry. */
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
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .streams = stream_buffers,
#else
   .streams = &g_streams,
#endif
   .job = &g_batch.job, .device = &g_dev, .job_failed = &g_batch.job.failed,
   .describe_submission = describe_submission, .trace = trace_submission,
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
finish_batch(bool discard, bool used_cache)
{
   pectin_finish_batch(&g_order, &g_finish, discard, used_cache);
}
#endif

static const struct pectin_pool g_pool;
static const struct pectin_order g_order = {
   .queue = &g_queue, .held = &g_pclear,
   .cache = &g_big_cache.used_in_batch, .load = &g_batch.job.load, .color = &g_batch.job.clear_color,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .open = &g_batch.record, .parked = &g_parked.record, .copy_job = copy_job,
   .save_clear = save_clear, .begin_clear = begin_held_clear,
   .asynchronous = has_async_v2, .off = mfws_off, .finish = finish_batch,
   .wait = wait_all_locked, .clock = mf_perf_now_ns,
#else
   .switches = &g_switches, .read = PECTIN_GRAPHICS_DIAGNOSTICS ? read_switches : NULL,
   .open = &g_batch, .parked = &g_parked, .trace = trace_access,
   .pool = &g_pool, .finish = &g_finish,
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool
submit_batch_locked(enum pectin_send mode)
{
   return pectin_order_submit(&g_order, mode);
}
#endif

#if 0 /* Rust performs the drain under the timed flush lock. */
static bool
flush_locked(void)
{
   return submit_batch_locked(PECTIN_DRAIN);
}
#endif

static struct pectin_displays g_twins; /* onepass, under g_lock */

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
twin_surface_locked(const struct pectin_scanout *twin, struct mf_surface *surface)
{
   g_batch.twin_bo = pectin_wrap_target(twin->client, true);
   mf_surface_init_raster(surface, &g_batch.twin_bo, twin->offset, twin->width, twin->height, twin->pitch,
                          MF_FORMAT_BGRA8_UNORM);
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_pool_source
pool_source(const struct mfws_surface *dst)
{
   return (struct pectin_pool_source){dst->gen, dst->surface_id, held_surface(dst)};
}

/* The V3D job retains pointers into g_batch and the slot pool. Install its
 * inline wrappers before initializing either of the native surfaces. */
static bool
create_pooled(const struct mfws_surface *dst, struct pectin_raster_storage storage,
              const struct pectin_scanout *twin, const float *clear)
{
   g_batch.dst_bo = pectin_wrap_target(target_storage(dst), false);
   memset(&g_batch.twin_bo, 0, sizeof(g_batch.twin_bo));
   g_batch.dst = *dst;
   mf_surface_init_raster(&g_batch.surf, &g_batch.dst_bo, dst->bo_offset, dst->width, dst->height,
                          dst->pitch, storage.format);
   struct mf_surface surf1;
   if (twin)
      twin_surface_locked(twin, &surf1);
   if (storage.separate_alpha)
      mf_surface_init_raster(&surf1, &g_batch.dst_bo, storage.alpha_offset, dst->width, dst->height,
                             dst->alpha_pitch, MF_FORMAT_R8_UINT);
   return mf_job_begin_pooled_mrt(&g_dev, &g_batch.job, &g_slots[g_queue.slots.current].pool, &g_batch.surf,
                                  storage.separate_alpha || twin ? &surf1 : NULL,
                                  clear ? MF_LOAD_CLEAR : MF_LOAD_LOAD, clear);
}

static void
configure_pooled(bool paired, bool bbox, bool tile_cover)
{
   g_batch.job.color1_out = paired;
   g_batch.job.render_bbox_only = bbox;
   g_batch.job.tile_cover = tile_cover;
   g_batch.foreign.count = 0;
   g_batch.blur[0] = 0;
}

static void
destroy_pooled(const char *fault)
{
   mf_job_destroy(&g_batch.job);
   if (fault)
      go_dead(fault);
}

static bool
attach_part(struct mf_job *part, uint32_t *draws)
{
   if (!mf_job_call(&g_batch.job, part))
      return false;
   *draws = part->draw_count;
   return true;
}
#endif

static const struct pectin_pool g_pool = {
   .order = &g_order, .displays = &g_twins,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .target = target_key, .source = pool_source,
   .wait = wait_slot_locked, .destroy = destroy_pooled, .attach = attach_part,
   .create = create_pooled, .configure = configure_pooled,
#else
   .held = &g_clear_dst, .saved = &g_batch.dst, .streams = &g_streams,
   .dst = &g_batch.dst_bo, .twin = &g_batch.twin_bo, .foreign_count = &g_batch.foreign.count, .blur = g_batch.blur,
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool
begin_locked(const struct mfws_surface *dst, const float clear[4])
{
   return pectin_begin_pooled(&g_pool, dst, clear);
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_texture_fields
texture_fields(const void *draw, uint32_t slot, int fmt)
{
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   struct pectin_texture_fields fields = {.surface = surface_fields(s, fmt, true)};
   if (!s->handle)
      fields.source = upload_source(s, fmt);
   return fields;
}

static struct pectin_client_texture
client_texture(const void *draw, uint32_t slot)
{
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   return (struct pectin_client_texture){
      .client = {.handle = s->handle, .va = s->va, .size = s->len, .surface_id = s->surface_id,
                 .generation = s->gen, .clean = s->gpu_clean != 0},
      .offset = s->bo_offset, .pitch = s->pitch, .alpha_offset = s->alpha_off, .alpha_pitch = s->alpha_pitch,
   };
}

static bool
same_upload(const void *draw, uint32_t slot, int fmt, struct pectin_binding binding)
{
   const struct mfws_draw *d = draw;
   return pectin_same_upload(binding, upload_data(&d->tex[slot], fmt));
}

static struct mf_bo *
create_upload(uint32_t bytes, const char *name, const char *label, bool cache)
{
   struct mf_bo *bo = mf_bo_create(&g_dev, bytes, name);
   if (!bo || (cache && !bo->map)) {
      logf_("mfws: %s BO (%u bytes) alloc failed", label, bytes);
      if (bo)
         mf_bo_destroy(&g_dev, bo);
      return NULL;
   }
   if (cache) {
      bo->no_sync = true;
      logf_("mfws: big cache BO allocated (%u MiB)", bytes >> 20);
   }
   return bo;
}

static void
destroy_upload(struct mf_bo *bo)
{
   mf_bo_destroy(&g_dev, bo);
}

static const struct pectin_upload_ops g_allocator = {
   .create = create_upload, .destroy = destroy_upload,
};

static bool
copy_upload(const void *draw, uint32_t slot, int fmt, struct pectin_binding binding, bool cache)
{
   const struct mfws_draw *d = draw;
   return pectin_copy_upload(binding, upload_data(&d->tex[slot], fmt), cache,
                             g_dev.ops == &mf_iokit_ops ? g_dev.backend : NULL);
}
#else
#if 0 /* Retained with the earlier upload projections. */
static struct pectin_upload_data
upload_fields(const void *draw, uint32_t slot, int fmt)
{
   const struct mfws_draw *d = draw;
   return upload_data(&d->tex[slot], fmt);
}
#endif

static void
log_upload(uint32_t bytes, const char *label, bool cached)
{
   if (cached)
      logf_("mfws: big cache BO allocated (%u MiB)", bytes >> 20);
   else
      logf_("mfws: %s BO (%u bytes) alloc failed", label, bytes);
}

static const struct pectin_upload_ops g_allocator = {.device = &g_dev, .log = log_upload};
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static bool
matches_held_target(const void *draw)
{
   const struct mfws_draw *d = draw;
   return same_surface(&d->dst, &g_clear_dst);
}

static bool
begin_draw(const void *draw)
{
   const struct mfws_draw *d = draw;
   return begin_locked(&d->dst, NULL);
}
#endif

static const struct pectin_texture_ops g_textures = {
   .order = &g_order, .foreign = &g_batch.foreign, .synced = &g_synced, .uploads = g_batch.uploads,
   .cache = &g_big_cache.snapshot, .pool = &g_uploads, .allocator = &g_allocator,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .fields = texture_fields, .texture = client_texture,
   .held_matches = matches_held_target, .begin = begin_draw,
   .matches = same_upload, .copy = copy_upload, .wait = wait_slot_locked,
#endif
};

static void
log_decline(uint32_t number, const char *why, const struct mfws_draw *d)
{
   logf_("mfws: declined #%u (%s): fs=%d op=%d in=[%d,%d] dst=%ux%u fmt=%d h=%u len=%u "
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
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .streams = stream_buffers, .has_room = mf_job_has_room,
#else
   .streams = &g_streams,
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
/* The comparison frame retains the draw through encoding. */
struct draw_frame {
   const struct mfws_draw *draw;
   struct stage_draw stages;
   float *vertices;
   struct draw_params *params;
   struct mf_surface uif;
   struct mf_submit_tfu tfu;
};

static void
select_target(void *context, bool track, bool blur, struct mfws_ref reads[2])
{
   const struct draw_frame *frame = context;
   const struct mfws_draw *d = frame->draw;
   struct read_area area = {0};
   if (track)
      read_area(d, blur, &area);
   for (int t = 0; t < frame->stages.ntex; ++t)
      reads[t] = ref_of(&d->tex[t]);
   switch_target_locked(&d->dst, ref_of(&d->dst), (uint64_t)d->dst.width * d->dst.height,
                        reads, frame->stages.ntex, &area);
}

static uint64_t
draw_keys(void *context, uint32_t *blocks, bool *unbounded)
{
   const struct draw_frame *frame = context;
   const struct mfws_draw *d = frame->draw;
   *unbounded = d->dst.fmt == MFWS_FMT_RGBA16F && d->unbounded;
   return texture_keys(g_cprogs, d, &frame->stages, blocks);
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static uint32_t
emit_draw(void *context, const struct pectin_raster *bl, const struct pectin_bound *bound,
          const struct pectin_selected *streams, uint32_t bytes, uint64_t key, struct mf_rect *clip)
{
   struct draw_frame *frame = context;
   frame->vertices = (float *)((uint8_t *)streams->vertex->map + g_batch.record.progress.vb_used);
   const uint32_t count = emit_vertices(frame->draw, frame->vertices, clip);
   if (count) {
      frame->params = (struct draw_params *)((uint8_t *)streams->params->map + streams->param_offset);
      write_params(frame->params, bytes, frame->draw, &frame->stages, key, bl->sb, bl->wm,
                   bound->pitch, bound->alpha_offset, bound->alpha_pitch);
   }
   return count;
}
#endif

#if 0 /* Retain the previous blur transfer for upstream comparison. */
enum { PECTIN_BLUR_DONE, PECTIN_BLUR_ALLOC_FAILED, PECTIN_BLUR_COPY_FAILED };
static uint32_t
blur_capacity(void)
{
   const struct mf_bo *bo = g_slots[g_queue.slots.current].blur_uif;
   return bo ? bo->size : 0;
}

static uint32_t
copy_blur(void *context, const struct pectin_bound *bound, struct blur_region crop, struct pectin_blur_copy copy,
          struct mf_surface **result)
{
   struct draw_frame *frame = context;
   struct mf_bo **bo = &g_slots[g_queue.slots.current].blur_uif;
   if (copy.allocate) {
      if (*bo)
         mf_bo_destroy(&g_dev, *bo);
      *bo = mf_bo_create_ex(&g_dev, crop.size, "mfws_blur", false);
      if (!*bo)
         return PECTIN_BLUR_ALLOC_FAILED;
      (*bo)->no_sync = true;
   }
   struct mf_surface raster;
   struct mf_submit_tfu tfu;
   mf_surface_init_raster(&raster, bound->buffers[0], copy.offset, crop.w, crop.h, bound->pitch[0], MF_FORMAT_RGBA16F);
   mf_surface_init_uif(&frame->uif, *bo, 0, crop.w, crop.h, MF_FORMAT_RGBA16F);
   if (!mf_tfu_raster_to_uif(&g_dev, &raster, &frame->uif, &tfu) || !g_dev.ops->submit_tfu(g_dev.backend, &tfu))
      return PECTIN_BLUR_COPY_FAILED;
   pectin_blur_crop(frame->params, crop.x, crop.y, crop.w, crop.h);
   *result = &frame->uif;
   return PECTIN_BLUR_DONE;
}
#endif

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct mf_bo **
blur_slot(void)
{
   return &g_slots[g_queue.slots.current].blur_uif;
}

static struct mf_surface *
prepare_blur(void *context, const struct pectin_bound *bound, struct blur_region crop, uint32_t offset,
             struct mf_bo *bo, struct draw_params **params)
{
   struct draw_frame *frame = context;
   struct mf_surface raster;
   mf_surface_init_raster(&raster, bound->buffers[0], offset, crop.w, crop.h, bound->pitch[0], MF_FORMAT_RGBA16F);
   mf_surface_init_uif(&frame->uif, bo, 0, crop.w, crop.h, MF_FORMAT_RGBA16F);
   *params = frame->params;
   return mf_tfu_raster_to_uif(&g_dev, &raster, &frame->uif, &frame->tfu) ? &frame->uif : NULL;
}

static bool
submit_blur(void *context)
{
   const struct draw_frame *frame = context;
   return g_dev.ops->submit_tfu(g_dev.backend, &frame->tfu);
}
#endif

static const struct pectin_blur_ops g_blur = {
   .device = &g_dev,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .slot = blur_slot, .create = mf_bo_create_ex, .destroy = mf_bo_destroy,
   .prepare = prepare_blur, .submit = submit_blur,
#else
   .streams = &g_streams,
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_pixels
draw_pixels(void *context, const struct pectin_bound *bound)
{
   const struct draw_frame *frame = context;
   struct pectin_pixels pixels = {
      .vertices = frame->vertices, .params = frame->params, .sources = {bound->samples[0], bound->samples[1]},
   };
   for (int t = 0; t < frame->stages.ntex; ++t)
      if (bound->buffers[t] && !bound->samples[t].handle)
         pixels.packed[t] = (const uint8_t *)bound->buffers[t]->map + bound->offsets[t];
   return pixels;
}

static bool
encode_draw(void *context, const struct pectin_draw_plan *plan, const struct pectin_raster *bl,
            const struct pectin_bound *bound, const struct pectin_draw_bindings *bindings)
{
   const struct draw_frame *frame = context;
   struct mf_draw md;
   draw_record(&md, *bindings, bl);
   if (g_batch.record.hash) {
      const struct pectin_pixels pixels = draw_pixels(context, bound);
      g_batch.record.hash = pectin_hash_draw(g_batch.record.hash, plan, &md, bl, &pixels, hash_bytes);
   }
   if (!mf_job_draw(&g_batch.job, &md)) {
      go_dead("draw encoding failed");
      return false;
   }
   const struct mf_rect clip = bindings->clip;
   cover_locked(frame->draw, bl->ntri, plan->opaque, clip.x0, clip.y0, clip.x1, clip.y1);
   return true;
}
#endif

static void
#ifdef PECTIN_COMPOSITOR_COMPARISON
trace_blur(void *context, struct mf_rect clip, struct blur_region crop, bool tiled)
#else
trace_blur(const struct mfws_draw *d, struct mf_rect clip, struct blur_region crop, bool tiled, int reach)
#endif
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   const struct draw_frame *frame = context;
   const struct mfws_draw *d = frame->draw;
#endif
   const struct mfws_surface *s = &d->tex[0];
#ifdef PECTIN_COMPOSITOR_COMPARISON
   const int reach = pectin_blur_reach(d->blur_off, d->blur_taps, s->width, s->height);
#endif
   snprintf(g_batch.blur, sizeof(g_batch.blur), "/b%dx%d:%ux%u:%dx%d:%d/%c%ux%u-g%u-l%u-f%u",
            d->blur_taps, d->blur_sym, s->width, s->height, clip.x1 - clip.x0, clip.y1 - clip.y0,
            reach, tiled ? 'T' : 'R', crop.w, crop.h, (unsigned)s->gpu_clean,
            (unsigned)s->linear, (unsigned)s->fmt);
}

#ifndef PECTIN_COMPOSITOR_COMPARISON
static struct mf_rect g_touch[512], g_full[256]; /* under g_lock */
#endif

static const struct pectin_render_ops g_render = {
   .textures = &g_textures, .job = &g_draw_job,
   .blur = &g_blur,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .settings = pipeline_settings, .keys = draw_keys, .pipeline = get_pipe,
   .select_target = select_target, .raster = raster_plan, .crop = blur_region,
   .emit = emit_draw, .encode = encode_draw, .destroy = destroy_recording,
#else
   .pipelines = &g_pipelines, .touch = &g_touch, .full = &g_full,
#endif
   .trace = trace_blur,
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_target_key
prepare_frame(void *context, const struct stage_draw *stages)
{
   struct draw_frame *frame = context;
   frame->stages = *stages;
   return target_key(&frame->draw->dst);
}
#endif

static const struct pectin_draw_ops g_draw = {
   .setup = &g_setup, .render = &g_render, .log = log_decline, .session = &g_session,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .prepare = prepare_frame,
#endif
};

int
mfws_draw(uint32_t conn, const struct mfws_draw *d)
{
#if 0 /* Retain the previous draw sequence for upstream comparison. */
   if (!mfws_enabled())
      return 0;
   pthread_mutex_lock(&g_lock);
   struct draw_frame frame = {.draw = d};
   const struct pectin_draw_result result = pectin_submit_draw(&g_draw, conn, d, &frame, false);
   pthread_mutex_unlock(&g_lock);
   return result.status;
#elif defined(PECTIN_COMPOSITOR_COMPARISON)
   struct draw_frame frame = {.draw = d};
   return pectin_submit_draw(&g_draw, conn, d, &frame, NULL);
#else
   return pectin_submit_draw(&g_draw, conn, d, NULL);
#endif
}

int
mfws_draw_alone(uint32_t conn, const struct mfws_draw *d, uint64_t *seq)
{
#if 0 /* Retain the previous standalone draw sequence for upstream comparison. */
   *seq = 0;
   if (!mfws_enabled())
      return 0;
   pthread_mutex_lock(&g_lock);
   struct draw_frame frame = {.draw = d};
   const struct pectin_draw_result result = pectin_submit_draw(&g_draw, conn, d, &frame, true);
   *seq = result.sequence;
   pthread_mutex_unlock(&g_lock);
   return result.status;
#elif defined(PECTIN_COMPOSITOR_COMPARISON)
   struct draw_frame frame = {.draw = d};
   return pectin_submit_draw(&g_draw, conn, d, &frame, seq);
#else
   return pectin_submit_draw(&g_draw, conn, d, seq);
#endif
}

void
mfws_wrote(uint32_t handle, uint64_t gen)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
   pectin_record_write(&g_batch.record, handle, gen);
   pthread_mutex_unlock(&g_lock);
#else
   pectin_record_write(&g_context, handle, gen);
#endif
}

void
mfws_onepass_pair(const struct mfws_surface *src, const struct mfws_surface *bgra)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
#if 0 /* Retain the previous pairing sequence for upstream comparison. */
   if (pectin_display_pair(display_fields(src), display_storage(bgra)))
      pectin_pair_scanout(&g_twins, target_key(src), scanout_storage(bgra));
#else
   pectin_attach_scanout(&g_twins, display_fields(src), display_storage(bgra), src, bgra, pair_layout);
#endif
   pthread_mutex_unlock(&g_lock);
#else
   pectin_attach_scanout(&g_context, src, bgra);
#endif
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_output
display_output(void)
{
   return (struct pectin_output){
      .handle = g_batch.twin_bo.handle, .draws = g_batch.record.progress.draws, .second = g_batch.job.color1_out,
      .stored = g_batch.job.color1_store, .copy = g_batch.job.has_copy,
   };
}

static bool
begin_scanout(const struct mfws_surface *source)
{
   return begin_locked(source, NULL);
}

static bool
copy_scanout(const struct pectin_scanout *display, const struct mf_rect *touch, uint32_t n, bool standalone)
{
   struct mf_surface copy;
   twin_surface_locked(display, &copy);
   if (standalone)
      return mf_job_copy_only(&g_batch.job, &copy, touch, n);
   return mf_job_copy(&g_batch.job, &copy, touch, n);
}

static void
write_scanout(const struct pectin_draw_bindings *bindings, const struct pectin_quad *quad)
{
   memcpy((uint8_t *)bindings->vertex->map + bindings->vertex_offset, quad->vertices, sizeof(quad->vertices));
}

static bool
encode_scanout(const struct pectin_draw_bindings *bindings, const struct pectin_quad *quad)
{
   write_scanout(bindings, quad);
   struct mf_draw md;
   draw_record(&md, *bindings, NULL);
   if (mf_job_draw(&g_batch.job, &md))
      return true;
   go_dead("draw encoding failed");
   return false;
}

static void
store_scanout(const struct mf_rect *touch, uint32_t n)
{
   mf_job_cover(&g_batch.job, touch, n, NULL, 0);
   g_batch.job.color1_store = true;
}

static void
destroy_scanout(bool reset_twin)
{
   if (reset_twin)
      memset(&g_batch.twin_bo, 0, sizeof(g_batch.twin_bo));
   mf_job_destroy(&g_batch.job);
}
#endif

static const struct pectin_scanout_ops g_scanout = {
   .order = &g_order, .displays = &g_twins, .job = &g_draw_job,
#ifdef PECTIN_COMPOSITOR_COMPARISON
   .output = display_output, .fields = display_fields, .target = target_key, .scanout = scanout_storage,
   .pipeline = get_pipe, .copy = copy_scanout,
   .begin = begin_scanout, .encode = encode_scanout, .store = store_scanout, .destroy = destroy_scanout,
#else
   .pipelines = &g_pipelines, .twin = &g_batch.twin_bo, .second = &g_batch.job.color1_out,
#endif
};

#ifndef PECTIN_COMPOSITOR_COMPARISON
static const struct pectin_context g_context = {
   .session = &g_session, .setup = &g_setup, .pool = &g_pool, .scanout = &g_scanout,
};
#endif

void
mfws_onepass_forget(uint32_t bgra_handle)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
   pectin_detach_scanout(&g_scanout, g_inited, bgra_handle);
   pthread_mutex_unlock(&g_lock);
#else
   pectin_detach_scanout(&g_context, bgra_handle);
#endif
}

int
mfws_copy_tiles(const struct mfws_surface *src, const struct mfws_surface *bgra, int (*rects)[4], int n)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
   const bool copied = pectin_copy_scanout(&g_scanout, g_inited, src, bgra, rects, n);
   pthread_mutex_unlock(&g_lock);
   return copied;
#else
   return pectin_copy_scanout(&g_context, src, bgra, rects, n);
#endif
}

int
mfws_onepass(const struct mfws_surface *src, uint32_t bgra_handle, int (*rects)[4], int n)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
   const bool stored = pectin_present_scanout(&g_scanout, g_inited, src, bgra_handle, rects, n);
   pthread_mutex_unlock(&g_lock);
   return stored;
#else
   return pectin_present_scanout(&g_context, src, bgra_handle, rects, n);
#endif
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
static void
replace_clear(const struct pectin_color *color)
{
   g_batch.job.load = MF_LOAD_CLEAR;
   g_batch.job.render_bbox_only = false;
   memcpy(g_batch.job.clear_color, color->rgba, sizeof(color->rgba));
}

static bool
begin_clear(const struct mfws_surface *dst, const struct pectin_color *color)
{
   return begin_locked(dst, color->rgba);
}

static bool
hardware_clear(uint32_t conn, const struct mfws_surface *dst, const struct pectin_color *color)
{
   pthread_mutex_lock(&g_lock);
   bool accepted = false;
   if (pectin_ws_initialize(&g_setup, conn)) {
#ifdef PECTIN_COMPOSITOR_COMPARISON
      switch_target_locked(dst, ref_of(dst), (uint64_t)dst->width * dst->height, NULL, 0, NULL);
      accepted = pectin_hardware_clear(&g_order, target_key(dst), dst, color, replace_clear, begin_clear);
#else
      accepted = pectin_hardware_clear(&g_order, target_key(dst), ref_of(dst), dst, color, replace_clear);
#endif
   }
   pthread_mutex_unlock(&g_lock);
   return accepted;
}

static bool
draw_clear(uint32_t conn, const struct mfws_surface *dst, const struct pectin_quad *quad)
{
   struct mfws_draw d;
   memset(&d, 0, sizeof(d));
   d.dst = *dst;
   d.op = MFWS_OP_COLOR;
   d.blend = MFWS_BLEND_NONE;
   d.write_mask = 15;
   d.clip_x1 = (int)dst->width;
   d.clip_y1 = (int)dst->height;
   d.verts = quad->vertices;
   d.count = 6;
   return mfws_draw(conn, &d);
}
#endif

int
mfws_clear(uint32_t conn, const struct mfws_surface *dst, const float rgba[4])
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!mfws_enabled() || !dst || !rgba || !dst->width || !dst->height)
      return 0;
   const struct pectin_color input = {{rgba[0], rgba[1], rgba[2], rgba[3]}};
   return pectin_clear_surface(conn, dst, clear_fields(dst), input, hardware_clear, draw_clear);
#else
   return pectin_submit_clear(&g_draw, conn, dst, rgba);
#endif
}

int
mfws_take_clear(const struct mfws_surface *dst)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited || !dst || !dst->handle)
      return 0;
   pthread_mutex_lock(&g_lock);
   const bool taken = pectin_order_take(&g_order, target_key(dst), held_surface(dst));
   pthread_mutex_unlock(&g_lock);
   return taken;
#else
   return pectin_order_take(&g_context, dst);
#endif
}

int
mfws_submit_async(void)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return 0;
   pthread_mutex_lock(&g_lock);
   /* Keep g_batch open across endEncoding so consecutive encoders targeting the same surface
    * (e.g. WindowServer's 6-12 back-to-back load=1 passes on the 1920x1080 display surface)
    * fuse into one V3D tile-binning job. Target switches still submit asynchronously inside
    * draw recording, and CPU accesses / commit call mfws_flush(). */
   const bool pending = pectin_end_encoding(&g_order);
   pthread_mutex_unlock(&g_lock);
   return pending;
#else
   return pectin_end_encoding(&g_context);
#endif
}

/* overlap: hand everything drawn so far to the GPU without waiting. Returns the number of the last job
 * (0: it has to be waited for with mfws_flush). Its slot stays pending, so every later flush still waits for it. */
uint64_t
mfws_submit_nowait(void)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return 0;
   pthread_mutex_lock(&g_lock);
   const uint64_t seq = pectin_order_nowait(&g_order);
   pthread_mutex_unlock(&g_lock);
   return seq;
#else
   return pectin_order_nowait(&g_context);
#endif
}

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
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return;
#if 0 /* Retain the previous timed drain for upstream comparison. */
   const uint64_t t0 = mf_perf_now_ns();
   pthread_mutex_lock(&g_lock);
   const bool had_work = flush_locked();
   pthread_mutex_unlock(&g_lock);
   mf_perf_record_flush((uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)),
                        mf_perf_now_ns() - t0, had_work);
#else
   pectin_flush(&g_session, &g_order, (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)));
#endif
#else
   pectin_flush(&g_context, (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)));
#endif
}

void
mfws_submit(void)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   submit_batch_locked(PECTIN_SUBMIT);
   pthread_mutex_unlock(&g_lock);
#else
   pectin_order_submit(&g_context);
#endif
}

void
mfws_submit_others(const struct mfws_surface *dst)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   pectin_submit_others(&g_pool, dst);
   pthread_mutex_unlock(&g_lock);
#else
   pectin_submit_others(&g_context, dst);
#endif
}

void
mfws_submit_before(struct mfws_ref dst, uint64_t pixels, const struct mfws_ref *reads, unsigned n)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   switch_target_locked(NULL, dst, pixels, reads, n, NULL);
   pthread_mutex_unlock(&g_lock);
#else
   pectin_submit_before(&g_context, dst, pixels, reads, n);
#endif
}

int
mfws_call(const struct mfws_surface *dst, struct mf_job *part, uint64_t *receipt)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   pthread_mutex_lock(&g_lock);
   const bool accepted = pectin_join_part(&g_pool, g_inited, dst, part, receipt);
   pthread_mutex_unlock(&g_lock);
   return accepted;
#else
   return pectin_join_part(&g_context, dst, part, receipt);
#endif
}

/* Switch word in pectin_off: "clearkeep" makes this an ordinary mfws_flush again. */
void
mfws_flush_for(const uint32_t *handles, unsigned n)
{
#ifdef PECTIN_COMPOSITOR_COMPARISON
   if (!g_inited)
      return;
#if 0 /* Retain the previous selective flush for upstream comparison. */
   if (PECTIN_GRAPHICS_DIAGNOSTICS) {
      /* All switch reads share the same cache under g_lock. Release it
       * before calling mfws_flush, which acquires the lock itself. */
      pthread_mutex_lock(&g_lock);
      const bool selective = pectin_order_selective_flush(&g_order);
      pthread_mutex_unlock(&g_lock);
      if (!selective) {
         mfws_flush();
         return;
      }
   }
   const uint64_t t0 = mf_perf_now_ns();
   pthread_mutex_lock(&g_lock);
   const bool had_work = pectin_order_flush_for(&g_order, handles, n);
   pthread_mutex_unlock(&g_lock);
   mf_perf_record_flush((uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)),
                        mf_perf_now_ns() - t0, had_work);
#else
   const uintptr_t caller = (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0));
   if (!pectin_try_flush_for(&g_session, &g_order, caller, handles, n, PECTIN_GRAPHICS_DIAGNOSTICS))
      mfws_flush();
#endif
#else
   const uintptr_t caller = (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0));
   if (!pectin_try_flush_for(&g_context, caller, handles, n, PECTIN_GRAPHICS_DIAGNOSTICS))
      mfws_flush();
#endif
}

const char *
mfws_stats(void)
{
   static char buf[256];
#ifdef PECTIN_COMPOSITOR_COMPARISON
   const struct pectin_ws_statistics stats = pectin_ws_statistics();
   const char *status = pectin_ws_dead() ? "OFF" : "on";
#else
   const char *status = NULL;
   const struct pectin_ws_statistics stats = pectin_ws_statistics(&status);
#endif
   snprintf(buf, sizeof(buf), "mfws %s: %llu GPU draws (%llu tris, %llu hwclr) in %llu jobs (%llu fused), "
            "%llu declined, %llu failures, submit %llu us (sub %llu + wait %llu)",
            status, (unsigned long long)stats.draws, (unsigned long long)stats.tris,
            (unsigned long long)stats.hw_clears, (unsigned long long)stats.timing.batches,
            (unsigned long long)stats.fused_encs, (unsigned long long)stats.declined,
            (unsigned long long)stats.failures, (unsigned long long)stats.timing.total,
            (unsigned long long)stats.timing.submission, (unsigned long long)stats.timing.wait);
   return buf;
}
