/* Native storage and platform calls for the Rust compositor. Adapted from
 * graphics/compositor/mfws.c at b2f5a42. All pointers in pectin_ws_context
 * are stationary. */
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

static struct mf_device g_dev;

#include "color_nir.h"

#ifdef PECTIN_COLOR_NIR_TEST
/* The stand-alone shader comparison links Mesa without the platform backend. */
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/ralloc.h"

struct pectin_color_builder
pectin_begin_color_probe(void *storage, bool fragment, const char *name, nir_shader **root)
{
   if (!name)
      return begin_color_shader(storage, fragment, root);
   nir_builder *b = storage;
   *b = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_VERTEX,
                                       mf_nir_options(&g_dev), "%s", name);
   *root = b->shader;
   return color_builder(b);
}

/* Bind the reference's declared inputs and outputs directly to Mesa locations,
 * independently of the production color_variable role and slot lookup. */
nir_variable *
pectin_reference_io(struct pectin_color_builder builder, unsigned binding, bool input,
                    unsigned width, const char *name)
{
   static const unsigned locations[] = {
      VERT_ATTRIB_GENERIC0, VERT_ATTRIB_GENERIC1, VERT_ATTRIB_GENERIC2, VARYING_SLOT_POS,
      VARYING_SLOT_VAR0, VARYING_SLOT_VAR1, FRAG_RESULT_DATA0, FRAG_RESULT_DATA1,
   };
   if (binding >= sizeof(locations) / sizeof(locations[0]) || (width != 1 && width != 2 && width != 4))
      abort();
   nir_variable *v = nir_variable_create(builder.nir->shader, input ? nir_var_shader_in : nir_var_shader_out,
                                         width == 1 ? glsl_uint_type() : glsl_vec_type(width), name);
   v->data.location = locations[binding];
   if (input && (binding == 4 || binding == 5))
      v->data.interpolation = INTERP_MODE_SMOOTH;
   return v;
}

/* Keep the texture sources and tile-buffer intrinsic independent of the
 * production adapter, as in mfws.c at 2bcf1b8. */
nir_def *
pectin_reference_txl(struct pectin_color_builder builder, nir_def *xy)
{
   nir_builder *b = builder.nir;
   if (xy->num_components != 2)
      abort();
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
   if (!t)
      abort();
   t->op = nir_texop_txl;
   t->sampler_dim = GLSL_SAMPLER_DIM_2D;
   t->coord_components = 2;
   t->dest_type = nir_type_float32;
   t->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, xy);
   t->src[1] = nir_tex_src_for_ssa(nir_tex_src_lod, nir_imm_float(b, 0));
   nir_def_init(&t->instr, &t->def, 4, 32);
   nir_builder_instr_insert(b, &t->instr);
   return &t->def;
}

nir_def *
pectin_reference_tlb(struct pectin_color_builder builder, unsigned target, unsigned component)
{
   if (target > 1 || component > 3)
      abort();
   nir_builder *b = builder.nir;
   return nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, target), .base = 0, .component = component);
}

nir_def *
pectin_color_undef(struct pectin_color_builder builder, unsigned components)
{
   return nir_undef(builder.nir, components, 32);
}

bool
pectin_compare_color_probe(nir_shader *actual, nir_shader *reference, bool complete)
{
   nir_validate_shader(reference, complete ? "reference compositor shader" : "compositor color");
   nir_validate_shader(actual, complete ? "Rust compositor shader" : "compositor color");
   struct blob a, b;
   blob_init(&a);
   blob_init(&b);
   nir_serialize(&a, reference, false);
   nir_serialize(&b, actual, false);
   bool equal = !a.out_of_memory && !b.out_of_memory && a.size && a.size == b.size && !memcmp(a.data, b.data, a.size);
   blob_finish(&a);
   blob_finish(&b);
   ralloc_free(reference);
   ralloc_free(actual);
   return equal;
}

void
pectin_color_message(bool error, const char *message)
{
   fprintf(error ? stderr : stdout, "%s\n", message);
   if (error)
      exit(1);
}

#else

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static _Atomic bool g_inited;

static struct pectin_recovery g_recovery = {.next_pause = 1000000000ull};
static struct pectin_held_clear g_pclear;
static FILE *g_log;
static struct mf_iokit g_kio;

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
               "storage_ffi.rs submission slot");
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

static uint32_t g_cprogs[31]; /* opcode lists seen, under g_lock */

#include "pipeline.h"

/* The locked cache owns the same slot in both arrays for the life of the device. */
static struct pectin_pipeline_slot g_pipe_slots[PECTIN_PIPELINE_SLOTS];
static struct mf_render_pipeline g_pipes[PECTIN_PIPELINE_SLOTS];
_Static_assert(sizeof(struct mf_render_pipeline) == 256 && _Alignof(struct mf_render_pipeline) == 8,
               "native pipeline array stride");

static const struct pectin_pipelines g_pipelines = {
   .programs = &g_cprogs, .slots = &g_pipe_slots, .device = &g_dev, .pipelines = g_pipes,
   .begin = begin_color_shader, .now_us = now_us,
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

static struct pectin_history g_synced;

static const struct pectin_finish g_finish = {
   .waits = &g_wait, .client = &g_dev.backend, .sources = &g_batch.foreign, .synced = &g_synced,
   .target = &g_batch.dst_bo, .twin = &g_batch.twin_bo.handle, .mix = hash_bytes,
   .uploads = &g_uploads,
   .streams = &g_streams,
   .job = &g_batch.job, .device = &g_dev, .job_failed = &g_batch.job.failed,
};

static const struct pectin_pool g_pool;
static const struct pectin_order g_order = {
   .queue = &g_queue, .held = &g_pclear,
   .cache = &g_big_cache.used_in_batch, .load = &g_batch.job.load, .color = &g_batch.job.clear_color,
   .switches = &g_switches, .read = PECTIN_GRAPHICS_DIAGNOSTICS ? read_switches : NULL,
   .open = &g_batch, .parked = &g_parked,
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

#endif /* PECTIN_COLOR_NIR_TEST */
