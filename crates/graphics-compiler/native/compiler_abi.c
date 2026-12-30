/* Native Mesa, pthread and Metal compiler adapters for the Rust renderer.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. Its retained implementation
 * serves the inclusion-based comparison workloads. These adapters share one
 * translation unit so each native operation uses the same locks and device. */
#include "mfcs.h"
#include "mfcs_dispatch.h"
#include "mfcs_pass.h"
#include "mfcs_render.h"
#include "mfcs_shadow.h"
#include "mfcs_texture.h"
#include "tile_pass.h"

#include <pthread.h>
#include <pthread/qos.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdarg.h>
#include <sys/sysctl.h>
#include <time.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "air2nir.h"
#include "mfv3d.h"
#include "mfv3d_iokit.h"

#include "broadcom/common/v3d_tiling.h"
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_serialize.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_control_flow.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/blend.h"
#include "util/box.h"
#include "util/hash_table.h"
#include "util/mesa-blake3.h"
#include "util/half_float.h"

#define MFCS_PARAM_UBO 31          /* NIR UBO index of mfcs' parameter block */
#define MFCS_TEX_SSBO_BASE 32      /* NIR SSBO index of texture slot 0's memory */
#define PARAM_GRID 0               /* uvec3 threads per grid, = MF_AIR_GRID_PARAM_OFF */
#define PARAM_TEX 16               /* per texture slot: width, height, pitch, max_level */
#define PARAM_BYTES (PARAM_TEX + 16 * MFCS_MAX_TEXTURES)
#define CS_PARAM_IB PARAM_BYTES    /* uvec2(imageblock_w, imageblock_h), = MF_AIR_IB_PARAM_OFF */
#define CS_PARAM_TEX_MIP (CS_PARAM_IB + 16) /* per slot t, level l: w, h, pitch, rel_off */
#define CS_PARAM_TEX_LAYERS (CS_PARAM_TEX_MIP + 16 * MFCS_MAX_TEXTURES * MFCS_MAX_LEVELS) /* per slot: images */
#define CS_PARAM_TG (CS_PARAM_TEX_LAYERS + 16 * MFCS_MAX_TEXTURES) /* per [[threadgroup(n)]]: offset */
#define CS_PARAM_BYTES (CS_PARAM_TG + 4 * MFCS_MAX_TG_BUFFERS + 4)
/* render stages: images per level in the 4th word of the PARAM_TEX slot (level 0 only) */
#define CS_ZERO_BYTES (4u << 10)    /* zeroes for declared buffers that are not bound */
#define SCRATCH_SIZE (64u << 10)   /* parameter block + setBytes data, per dispatch */
#define V3D_MAX_WG 256u
#define MFCS_MAX_COARSEN_WG 1024u

_Static_assert(CS_PARAM_TG == MF_AIR_TG_PARAM_OFF && MFCS_MAX_TG_BUFFERS == MF_AIR_MAX_TG_BUFFERS,
               "threadgroup buffer offsets: air2nir and mfcs disagree");
_Static_assert(MFCS_PARAM_UBO == MF_AIR_IB_PARAM_UBO && CS_PARAM_IB == MF_AIR_IB_PARAM_OFF,
               "imageblock param UBO layout must match air2nir.h");
_Static_assert(PARAM_GRID == MF_AIR_GRID_PARAM_OFF, "threads per grid: air2nir and mfcs disagree");

/* ---- state -------------------------------------------------------------- */

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
/* AIR -> NIR translation (LLVM) of pipeline creation, kept out of g_lock so
 * running passes are not held up by it */
static pthread_mutex_t g_front_lock = PTHREAD_MUTEX_INITIALIZER;
static struct mf_iokit g_kio;
/* Read errors and timings from the active IOKit backend, which may be supplied by the caller. */
static struct mf_iokit *g_kio_used;
static const struct pectin_pending_ops rp_pending_ops;
static void rp_drain_locked(void);
static void rp_wait_handle_locked(uint32_t handle);
static void rp_wait_access_locked(uint32_t handle, uint32_t va, bool shared_read);
/* The IOKit backend can serve shader workers while the renderer holds g_lock. */
static inline uint32_t rp_last_kr(void)
{
   return g_kio_used ? __atomic_load_n(&g_kio_used->last_kr, __ATOMIC_RELAXED) : 0u;
}
static inline uint64_t rp_last_job_us(void)
{
   return g_kio_used ? __atomic_load_n(&g_kio_used->last_job_us, __ATOMIC_RELAXED) : 0u;
}
static struct mf_device g_dev;
static const struct pectin_render_queue rp_queue = {
   .device = &g_dev, .client = &g_kio_used,
};
static bool g_inited, g_ok;
static struct mf_bo *g_scratch;
static FILE *g_log;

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

int
mfcs_set_shader_cache_dir(const char *dir)
{
   pthread_mutex_lock(&g_lock);
   const int ok = g_ok && mf_device_set_shader_cache_dir(&g_dev, dir);
   pthread_mutex_unlock(&g_lock);
   return ok;
}

static FILE *
cs_setup_begin(const struct pectin_cs_backend *setup)
{
   g_inited = true;
   if (!g_log && getenv("MFCS_LOG"))
      g_log = fopen(getenv("MFCS_LOG"), "a");
   g_kio_used = setup->ops == &mf_iokit_ops ? setup->backend : NULL;
   return g_log;
}

static void
cs_setup_publish(const struct pectin_cs_backend *setup, bool ok)
{
   g_ok = ok;
   if (!setup->supplied)
      logf_("mfcs: init conn 0x%x -> %s", setup->conn, g_ok ? "ready" : "failed");
}

static void
cs_scratch_failed(void)
{
   logf_("mfcs: scratch BO allocation failed");
}

static void
cs_cache_status(bool enabled)
{
   logf_("mfcs: disk cache %s", enabled ? "enabled" : "unavailable");
}

static int
cs_initialize(struct pectin_cs_backend setup)
{
   pthread_mutex_lock(&g_lock);
   setup.device = &g_dev;
   setup.scratch = &g_scratch;
   const bool ok = pectin_cs_initialize(&setup, g_inited, g_ok, cs_setup_begin, cs_setup_publish,
                                        cs_scratch_failed, cs_cache_status, &rp_pending_ops);
   pthread_mutex_unlock(&g_lock);
   return ok;
}

int
mfcs_init(uint32_t conn)
{
   return cs_initialize((struct pectin_cs_backend){.ops = &mf_iokit_ops, .backend = &g_kio, .conn = conn});
}

int
mfcs_init_backend(const struct mf_backend_ops *ops, void *backend)
{
   return cs_initialize((struct pectin_cs_backend){.ops = ops, .backend = backend, .supplied = true});
}

/* ---- pipelines and variants ------------------------------------------------ */

#define SMP_LOD_ONE 256u
#define SMP_LOD_TOP 0xfffu
struct rp_unit {
   uint8_t tex;   /* texture slot */
   uint8_t smp;   /* sampler key index (argument samplers, then inline), 0xff = none (read) */
};

struct variant_key {
   uint32_t raster_reads;
   uint32_t local[3];
   uint32_t whole[3];             /* of a whole group; local is smaller for a partial one (pectin_cs_plan) */
   uint8_t bounded;               /* dispatchThreads: guard against the thread count */
   uint8_t coarsened;             /* virtual threadgroup > 256 coarsened onto 256x1x1 HW WG */
   uint16_t ib_w, ib_h;           /* explicit compute imageblock dimensions (0 = none) */
   uint16_t tg_len[MFCS_MAX_TG_BUFFERS]; /* [[threadgroup(n)]] buffer bytes (16-aligned, 0 = unused) */
   uint8_t tex_fmt[MFCS_MAX_TEXTURES];   /* one-based format key, 0 = unused */
   uint32_t tex_swz[MFCS_MAX_TEXTURES];  /* channel swizzle of reads (pectin_texture_swizzle), 0 = none */
   struct sampler_key smp[MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS];   /* + inline samplers */
};

struct variant {
   float us_per_wg;      /* measured GPU time of one workgroup, the highest of late; 0 = not run yet */
   float peak_us;        /* the highest ever */
   bool uneven;          /* has a loop that runs a different number of times per thread */
   struct variant_key key;
   struct mf_compute_pipeline cp;
   struct rp_unit units[MF_CS_MAX_TEXTURES];
   struct compute_fetches fetches;
   uint32_t nunits;
   bool ok;
   struct variant *next;
};

struct mfcs_pipeline {
   nir_shader *tmpl;
   struct mf_air_info info;
   char name[128];
   struct pectin_cs_usage usage;
   uint32_t exact_tex_mask;   /* mfcs_pipeline_set_exact_sampling */
   struct variant *variants;
   uint32_t nvariants;
};

static bool
is_ib_flush(const nir_instr *instr)
{
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   const nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   return in->intrinsic == nir_intrinsic_image_store &&
          nir_intrinsic_image_dim(in) == GLSL_SAMPLER_DIM_SUBPASS;
}

static bool
is_parallel_ib_flush(const nir_instr *instr)
{
   if (!is_ib_flush(instr))
      return false;
   return (nir_intrinsic_access(nir_instr_as_intrinsic(instr)) & ACCESS_COHERENT) != 0;
}

static bool
is_wg_barrier(const nir_instr *instr)
{
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   const nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   return in->intrinsic == nir_intrinsic_barrier &&
          nir_intrinsic_execution_scope(in) != SCOPE_NONE;
}

#include "mfcs_coarsen.h"

/* Resume the same function, block and instruction walk as nir_foreach_*.
 * Both template resource scans and fragment field discovery are read-only. */
struct shader_scan {
   nir_shader *shader;
   nir_function *function;
   nir_block *block;
   nir_instr *instruction;
};

static nir_function_impl *
scan_next_function(struct shader_scan *scan)
{
   if (!scan->function)
      scan->function = nir_foreach_function_with_impl_first(scan->shader);
   else if (!nir_foreach_function_with_impl_next(&scan->function))
      return NULL;
   if (!scan->function)
      return NULL;
   nir_function_impl *impl = scan->function->impl;
   scan->block = nir_start_block(impl);
   scan->instruction = nir_block_first_instr(scan->block);
   return impl;
}

static nir_instr *
scan_next_instruction(struct shader_scan *scan)
{
   while (scan->block) {
      if (scan->instruction) {
         nir_instr *instr = scan->instruction;
         scan->instruction = nir_instr_next(instr);
         return instr;
      }
      scan->block = nir_block_cf_tree_next(scan->block);
      if (scan->block)
         scan->instruction = nir_block_first_instr(scan->block);
   }
   return NULL;
}

struct cs_scan {
   struct shader_scan walk;
   struct wg_context workgroup;
};

struct cs_scan_source {
   struct cs_scan *cursor;
   nir_shader *shader;
   struct pectin_cs_usage *usage;
   uint32_t shared, buffers;
};

struct cs_access {
   const char *name;
   const unsigned *sampler;
   uint32_t index, texture_op;
   bool fixed;
};

struct pectin_cs_analysis {
   const struct wg_operations *workgroup;
   struct cs_scan_source (*template_source)(void *);
   struct cs_scan_source (*divergence_source)(void *);
   struct wg_context *(*function)(struct cs_scan *, bool);
   bool (*access)(struct cs_scan *, struct cs_access *);
   void (*release)(void *);
};

_Static_assert(sizeof(struct cs_scan_source) == 32 && _Alignof(struct cs_scan_source) == 8 &&
               offsetof(struct cs_scan_source, cursor) == 0 && offsetof(struct cs_scan_source, shader) == 8 &&
               offsetof(struct cs_scan_source, usage) == 16 && offsetof(struct cs_scan_source, shared) == 24 &&
               offsetof(struct cs_scan_source, buffers) == 28, "cs_scan_source");
_Static_assert(sizeof(struct cs_access) == 32 && _Alignof(struct cs_access) == 8 &&
               offsetof(struct cs_access, name) == 0 && offsetof(struct cs_access, sampler) == 8 &&
               offsetof(struct cs_access, index) == 16 && offsetof(struct cs_access, texture_op) == 20 &&
               offsetof(struct cs_access, fixed) == 24, "cs_access");
_Static_assert(sizeof(struct pectin_cs_analysis) == 48 && _Alignof(struct pectin_cs_analysis) == 8 &&
               offsetof(struct pectin_cs_analysis, workgroup) == 0 && offsetof(struct pectin_cs_analysis, template_source) == 8 &&
               offsetof(struct pectin_cs_analysis, divergence_source) == 16 && offsetof(struct pectin_cs_analysis, function) == 24 &&
               offsetof(struct pectin_cs_analysis, access) == 32 && offsetof(struct pectin_cs_analysis, release) == 40,
               "pectin_cs_analysis");

static const struct pectin_cs_analysis cs_analysis;

static struct wg_context *
cs_next_function(struct cs_scan *scan, bool divergence)
{
   nir_function_impl *impl = scan_next_function(&scan->walk);
   if (!impl)
      return NULL;
   scan->workgroup = (struct wg_context){ .impl = impl, .scan = divergence ? WG_DIVERGENCE : WG_BARRIERS };
   return &scan->workgroup;
}

/* Keep Mesa cursor and source access here. Rust reads the sampler only
 * for a sampling operation, before asking the cursor for the next operand. */
static bool
cs_next_access(struct cs_scan *scan, struct cs_access *out)
{
   _Static_assert(nir_texop_txf == 4 && nir_texop_txf_ms == 5 &&
                  nir_texop_txs == 8 && nir_texop_query_levels == 11, "Mesa texture operations");
   nir_instr *instr;
   while ((instr = scan_next_instruction(&scan->walk))) {
      if (instr->type == nir_instr_type_tex) {
         const nir_tex_instr *t = nir_instr_as_tex(instr);
         *out = (struct cs_access){ .texture_op = t->op, .fixed = true, .index = t->texture_index,
                                   .sampler = &t->sampler_index };
         return true;
      }
      if (instr->type != nir_instr_type_intrinsic)
         continue;
      const nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
      const nir_src *index = NULL;
      switch (in->intrinsic) {
      case nir_intrinsic_store_ssbo:
         index = &in->src[1];
         break;
      case nir_intrinsic_load_ubo:
      case nir_intrinsic_load_ssbo:
      case nir_intrinsic_get_ssbo_size:
      case nir_intrinsic_ssbo_atomic:
      case nir_intrinsic_ssbo_atomic_swap:
      case nir_intrinsic_image_store:
         index = &in->src[0];
         break;
      default:
         break;
      }
      const bool fixed = index && nir_src_is_const(*index);
      *out = (struct cs_access){ .name = nir_intrinsic_infos[in->intrinsic].name, .fixed = fixed,
                                .index = fixed ? (uint32_t)nir_src_as_uint(*index) : 0 };
      return true;
   }
   return false;
}

struct mfcs_pipeline *
mfcs_pipeline_create(const void *bitcode, size_t size, const char *name,
                     const struct mf_air_constants *constants, char *err, size_t err_size)
{
   return mfcs_pipeline_create_linked(bitcode, size, name, constants, NULL, 0, err, err_size);
}

struct cs_creation {
   const void *bitcode;
   size_t size;
   const char *name;
   const struct mf_air_constants *constants;
   const struct mfrp_linked_function *linked;
   unsigned linked_count;
   bool opencl;
   char *err;
   size_t err_size;
   struct mfcs_pipeline *pipeline;
   struct cs_scan scan;
};

/* The compiler calls AIR directly while these inputs and unpublished
 * pipeline fields are borrowed from a single native creation job. */
struct pectin_air_stage {
   struct mf_device *device;
   const void *bitcode;
   size_t size;
   const char *name;
   const struct mf_air_constants *constants;
   const struct mfrp_linked_function *linked;
   uint32_t count;
   bool opencl;
   struct mf_air_info *info;
   struct nir_shader **shader;
   char *error;
   size_t capacity;
};
_Static_assert(sizeof(struct pectin_air_stage) == 88 && _Alignof(struct pectin_air_stage) == 8 &&
               offsetof(struct pectin_air_stage, device) == 0 && offsetof(struct pectin_air_stage, bitcode) == 8 &&
               offsetof(struct pectin_air_stage, size) == 16 && offsetof(struct pectin_air_stage, name) == 24 &&
               offsetof(struct pectin_air_stage, constants) == 32 && offsetof(struct pectin_air_stage, linked) == 40 &&
               offsetof(struct pectin_air_stage, count) == 48 && offsetof(struct pectin_air_stage, opencl) == 52 &&
               offsetof(struct pectin_air_stage, info) == 56 && offsetof(struct pectin_air_stage, shader) == 64 &&
               offsetof(struct pectin_air_stage, error) == 72 && offsetof(struct pectin_air_stage, capacity) == 80,
               "pectin_air_stage");

static struct pectin_air_stage
cs_begin_translation(void *storage)
{
   struct cs_creation *job = storage;
   struct mfcs_pipeline *p = job->pipeline;
   pthread_mutex_lock(&g_lock);
   return (struct pectin_air_stage){ &g_dev, job->bitcode, job->size, job->name, job->constants, job->linked,
                                    job->linked_count, job->opencl, &p->info, &p->tmpl, job->err, job->err_size };
}

static void
cs_end_translation(void)
{
   pthread_mutex_unlock(&g_lock);
}

static struct cs_scan_source
cs_template_source(void *storage)
{
   struct cs_creation *job = storage;
   struct mfcs_pipeline *p = job->pipeline;
   job->scan.walk = (struct shader_scan){ .shader = p->tmpl };
   return (struct cs_scan_source){ &job->scan, p->tmpl, &p->usage, p->tmpl->info.shared_size, p->info.tg_buffer_mask };
}

/* Use the SDK's native exclusive fopen variant for diagnostic dumps. */
static void
cs_dump(void *context, const char *path)
{
   const struct cs_creation *job = context;
   FILE *f = fopen(path, "wx");
   if (f) {
      fwrite(job->bitcode, 1, job->size, f);
      fclose(f);
   }
}

static bool
cs_create_step(void *context, uint8_t step)
{
   struct cs_creation *job = context;
   struct mfcs_pipeline *p = job->pipeline;
   const char *name = job->name;
   switch (step) {
   case CS_PIPELINE_NO_BACKEND:
      snprintf(job->err, job->err_size, "mfcs: GPU back end not initialised");
      break;
   case CS_PIPELINE_ALLOCATE:
      job->pipeline = calloc(1, sizeof(*p));
      if (!job->pipeline)
         snprintf(job->err, job->err_size, "out of memory");
      return job->pipeline != NULL;
   case CS_PIPELINE_IS_KERNEL:
      return p->info.stage == MESA_SHADER_COMPUTE;
   case CS_PIPELINE_WRONG_STAGE:
      snprintf(job->err, job->err_size, "%s is not a kernel function", name);
      break;
   case CS_PIPELINE_RELEASE_SHADER:
      ralloc_free(p->tmpl);
      break;
   case CS_PIPELINE_FREE:
      free(p);
      break;
   case CS_PIPELINE_SCAN:
      snprintf(p->name, sizeof(p->name), "%s", name);
      break;
   case CS_PIPELINE_PRINT_SHADER:
      if (g_log && getenv("MFCS_LOG_NIR"))
         nir_print_shader(p->tmpl, g_log);
      break;
   case CS_PIPELINE_LOG:
      logf_("mfcs: pipeline %s: %u LLVM instructions, buffers 0x%x textures r 0x%x w 0x%x q 0x%x, "
            "samplers 0x%x (+%u inline), %s", name, p->info.instructions, p->info.buffer_mask,
            p->usage.tex_read_mask, p->usage.tex_write_mask, p->usage.tex_query_mask, p->usage.smp_mask,
            p->info.inline_sampler_count, p->usage.retile_ok ? "re-tileable" : "fixed threadgroup shape");
      break;
   default: abort();
   }
   return true;
}

static struct mfcs_pipeline *
pipeline_create(const void *bitcode, size_t size, const char *name, const struct mf_air_constants *constants,
                const struct mfrp_linked_function *linked, unsigned linked_count, bool opencl, char *err, size_t err_size)
{
   err[0] = 0;
   struct cs_creation job = {
      .bitcode = bitcode, .size = size, .name = name, .constants = constants, .linked = linked,
      .linked_count = linked_count, .opencl = opencl, .err = err, .err_size = err_size,
   };
   return pectin_cs_create(g_ok, &job, name, cs_dump, cs_create_step, &cs_analysis, cs_begin_translation, cs_end_translation)
             ? job.pipeline : NULL;
}

struct mfcs_pipeline *
mfcs_pipeline_create_linked(const void *bitcode, size_t size, const char *name,
                            const struct mf_air_constants *constants, const struct mfrp_linked_function *linked,
                            unsigned linked_count, char *err, size_t err_size)
{
   return pipeline_create(bitcode, size, name, constants, linked, linked_count, false, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_opencl(const void *bitcode, size_t size, const char *name, char *err, size_t err_size)
{
   return pipeline_create(bitcode, size, name, NULL, NULL, 0, true, err, err_size);
}

_Static_assert(MF_AIR_MAX_FUNCTION_CONSTANTS == 128 && MF_AIR_FC_BYTES == 16 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, set) == 0 && offsetof(struct mf_air_constants, value) == 16,
               "AIR function constants");

struct mfcs_pipeline *
mfcs_pipeline_create_fc(const void *bitcode, size_t size, const char *name,
                        const uint64_t fc_set[2], const uint32_t fc_val[128],
                        char *err, size_t err_size)
{
   struct mf_air_constants c;
   const bool supplied = fc_set && pectin_pack_constants(fc_set, fc_val, false, &c);
   return mfcs_pipeline_create(bitcode, size, name, supplied ? &c : NULL, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_raw(const void *bitcode, size_t size, const char *name,
                         const uint64_t fc_set[2], const uint8_t fc_bytes[128][16],
                         char *err, size_t err_size)
{
   struct mf_air_constants c;
   const bool supplied = fc_set && fc_bytes && pectin_pack_constants(fc_set, fc_bytes, true, &c);
   return mfcs_pipeline_create(bitcode, size, name, supplied ? &c : NULL, err, err_size);
}

static void cs_release_variants_locked(struct mfcs_pipeline *p);

void
mfcs_pipeline_destroy(struct mfcs_pipeline *p)
{
   if (!p)
      return;
   pthread_mutex_lock(&g_lock);
   cs_release_variants_locked(p);
   pthread_mutex_unlock(&g_lock);
   ralloc_free(p->tmpl);
   free(p);
}

_Static_assert(V3D_MAX_WG == 256 && MFCS_MAX_COARSEN_WG == 1024, "Rust workgroup limits");
_Static_assert(sizeof(struct mfcs_properties) == 24 && _Alignof(struct mfcs_properties) == 8 &&
               offsetof(struct mfcs_properties, advertised) == 0 && offsetof(struct mfcs_properties, capacity) == 4 &&
               offsetof(struct mfcs_properties, reported) == 8 && offsetof(struct mfcs_properties, execution_width) == 12 &&
               offsetof(struct mfcs_properties, imageblock) == 16, "compute pipeline properties");

struct mfcs_properties
mfcs_pipeline_properties(const struct mfcs_pipeline *p, size_t requested, size_t width, size_t height)
{
   return pectin_cs_properties(p ? &p->usage : NULL, p ? p->info.imageblock_pixel_bytes : 0, requested, width, height);
}

bool
mfcs_pipeline_layout(const struct mfcs_pipeline *p, const struct pectin_tile_descriptor *descriptor,
                     struct pectin_pipeline_layout *layout, struct pectin_tile_reason *reason)
{
   return pectin_cs_pipeline_layout(&p->usage, p->info.tile_rt_mask, p->info.imageblock_pixel_bytes,
                                    descriptor, layout, reason);
}

bool
mfcs_pipeline_tile_plan(const struct mfcs_pipeline *p, struct pectin_tile_dispatch request, const void *context,
                        pectin_tile_reader read, struct pectin_tile_plan *plan, struct pectin_tile_reason *reason)
{
   return pectin_cs_tile_plan(&p->usage, p->info.tile_rt_mask, request, context, read, plan, reason);
}

uint32_t
mfcs_pipeline_max_threads(const struct mfcs_pipeline *p)
{
   return mfcs_pipeline_properties(p, 0, 0, 0).advertised;
}

uint32_t
mfcs_pipeline_most_threads(const struct mfcs_pipeline *p)
{
   return mfcs_pipeline_properties(p, 0, 0, 0).capacity;
}

uint32_t
mfcs_pipeline_static_shared(const struct mfcs_pipeline *p)
{
   return p ? p->tmpl->info.shared_size : 0;
}

uint32_t
mfcs_pipeline_tg_buffer_mask(const struct mfcs_pipeline *p)
{
   return p ? p->info.tg_buffer_mask : 0;
}

uint32_t
mfcs_pipeline_tg_buffer_size(const struct mfcs_pipeline *p, unsigned n)
{
   return p && n < MFCS_MAX_TG_BUFFERS ? p->info.tg_buffer_size[n] : 0;
}

uint32_t
mfcs_pipeline_imageblock_pixel_bytes(const struct mfcs_pipeline *p)
{
   return p ? p->info.imageblock_pixel_bytes : 0;
}

uint32_t
mfcs_pipeline_tile_rt_mask(const struct mfcs_pipeline *p)
{
   return p ? p->info.tile_rt_mask : 0;
}

uint32_t
mfcs_pipeline_tex_write_mask(const struct mfcs_pipeline *p)
{
   return p ? p->usage.tex_write_mask : 0;
}

int
mfcs_pipeline_reads_addresses(const struct mfcs_pipeline *p)
{
   return p && p->info.reads_addresses;
}

static int
arg_resource(const struct mf_air_info *info, uint32_t i, struct mfcs_arg_resource *out)
{
   if (i >= info->arg_resource_count)
      return 0;
   const struct mf_air_arg_resource *r = &info->arg_resources[i];
   *out = (struct mfcs_arg_resource){ .offset = r->offset, .buffer = r->buffer, .slot = r->slot, .sampler = r->sampler };
   return 1;
}

int
mfcs_pipeline_arg_resource(const struct mfcs_pipeline *p, uint32_t i, struct mfcs_arg_resource *out)
{
   return arg_resource(&p->info, i, out);
}

void
mfcs_pipeline_set_exact_sampling(struct mfcs_pipeline *p, uint32_t tex_mask)
{
   if (p)
      p->exact_tex_mask = tex_mask;
}

/* ---- texture lowering (raw memory) -------------------------------------- */

struct lower_ctx {
   const uint8_t *tex_fmt;            /* per texture slot: one-based format key */
   /* per texture slot: channel swizzle of what memory-path reads and samples return (pectin_texture_swizzle;
    * 0 = none). TMU reads get it in the texture state instead. */
   const uint32_t *tex_swz;
   const struct sampler_key *smp;     /* MFCS_MAX_SAMPLERS + inline samplers */
   /* render stages read texture memory as UBOs (TMU loads) at tex_mem_base + t
    * and find their sizes at parameter slot tex_param_base + t; compute
    * kernels use SSBOs MFCS_TEX_SSBO_BASE + t (they may also write) */
   bool ubo;
   /* render stages: a texture slot without a texture reads as zero (Metal leaves reads of
    * unbound textures undefined; uber shaders declare textures they only use on some paths) */
   bool unbound_zero;
   /* fragment / compute functions: read-only sampling goes to the TMU where the format allows;
    * each (texture, sampler) pair becomes one combined V3D texture unit */
   struct rp_unit *units;
   struct compute_fetches *fetches;
   uint32_t *nunits, *tex32;
   uint32_t tmu_forbidden_mask;       /* bit t = slot t must stay on raw memory (e.g. written in CS) */
   uint32_t max_units;                /* 0 = MF_MAX_DRAW_TEXTURES */
   unsigned tex_mem_base, tex_param_base;
   /* render stages: levels past 0 of texture slot t come from mip table slot
    * mip_slot_base + t of the parameter block (RP_MIP_TABLE); *mip_used gets its bit */
   uint32_t *mip_used;
   unsigned mip_slot_base;
   uint32_t ib_w, ib_h; /* compute explicit imageblock size (0 = none) */
   uint32_t local[3];   /* compute logical workgroup size (0 = unspecified) */
   bool has_ib_flush;   /* shader contains deferred imageblock slice flush(es) */
   char *err;
   size_t err_size;
   bool failed;
};

static nir_def *
param(nir_builder *b, unsigned byte_off, unsigned ncomp)
{
   return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, MFCS_PARAM_UBO), nir_imm_int(b, (int)byte_off),
                       .align_mul = 16, .align_offset = byte_off % 16, .range_base = 0, .range = ~0u);
}

static bool
def_is_const_zero(const nir_def *d)
{
   if (!d || nir_def_instr(d)->type != nir_instr_type_load_const)
      return false;
   return nir_instr_as_load_const(nir_def_instr(d))->value[0].u32 == 0;
}

/* Render stages' mip table: after the parameter slots, per table slot 16
 * entries of 16 bytes - levels 0..14 as kernels have them (width, height, pitch, offset from
 * level 0; levels past the texture's last repeat it) and in entry 15 the last level. Filled by
 * mfrp_draw for the slots a variant uses. */
#define RP_MIP_TABLE 768
#define RP_MIP_SLOT_BYTES 256

#include "mfcs_sample.h"

_Static_assert(MF_AIR_TEX_2D == 0 && MF_AIR_TEX_1D == 1 && MF_AIR_TEX_1D_ARRAY == 2 &&
               MF_AIR_TEX_CUBE == 3 && MF_AIR_TEX_2D_ARRAY == 4 && MF_AIR_TEX_3D == 5 &&
               MF_AIR_TEX_CUBE_ARRAY == 6 && MF_AIR_TEX_2D_DEPTH == 7 && MF_AIR_TEX_2D_ARRAY_DEPTH == 8 &&
               MF_AIR_TEX_CUBE_DEPTH == 9 && MF_AIR_TEX_2D_MS == 10 && MF_AIR_TEX_2D_MS_DEPTH == 11 &&
               MF_AIR_TEX_CUBE_ARRAY_DEPTH == 12, "AIR texture dimensions");
_Static_assert(MFCS_TEX_2D == 0 && MFCS_TEX_1D == 1 && MFCS_TEX_1D_ARRAY == 2 && MFCS_TEX_2D_ARRAY == 3 &&
               MFCS_TEX_3D == 4 && MFCS_TEX_CUBE == 5 && MFCS_TEX_2D_MS == 6 && MFCS_TEX_CUBE_ARRAY == 7,
               "Metal texture kinds");

#include "mfcs_tmu.h"
#include "nir_pass.h"

/* ---- Parallel workgroup imageblock slice flush ----------------------------
 * Apple QuartzCore AIR calls air.write_imageblock_slice_to_texture_2d inside a
 * single-thread `if (tid == 0)` guard (on Apple silicon that is a 1-instruction
 * tile DMA). Lowering it serially on thread 0 leaves 255/256 V3D threads idle
 * while 1 thread issues 1,024+ sequential shared-memory reads and DRAM writes.
 *
 * Instead:
 *   1. hoist_imageblock_flushes() runs BEFORE coarsen_workgroup (when !bounded)
 *      to lift each deferred flush (image_store with GLSL_SAMPLER_DIM_SUBPASS)
 *      out of its workgroup-uniform `if (tid == 0)` guard (directly unwrapping
 *      pure thread-0 guards with zero shared-memory overhead, or falling back
 *      to a 48-byte shared mailbox for general guarded flushes) and brackets it
 *      with workgroup barriers whenever not already present.
 *   2. coarsen_workgroup() treats marked flushes (ACCESS_COHERENT) as workgroup-
 *      collective operations outside any virtual-thread `k` loop.
 *   3. lower_imageblock_flushes() runs AFTER coarsen_workgroup with the exact
 *      physical hardware workgroup size (e.g. 256), emitting a flat parallel
 *      loop over `hw_tid = 0..phys_wg_size-1` (or zero-loop 1-pixel-per-thread
 *      when sx*sy <= phys_wg_size), hoisting mip parameters once, using zero-division
 *      bitops for power-of-2 widths, and raw 64/128-bit shared->SSBO copies when
 *      imageblock and texture formats match bit-for-bit. */

static void
emit_wg_shared_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}

#include "mfcs_hoist.h"

#include "mfcs_imageblock.h"

static bool
cs_cleanup_pass(void *shader, uint8_t pass)
{
   nir_shader *s = shader;
   bool progress = false;
   switch (pass) {
   case CS_LOWER_VARS_TO_SSA: NIR_PASS(_, s, nir_lower_vars_to_ssa); break;
   case CS_COPY_PROP: NIR_PASS(progress, s, nir_opt_copy_prop); break;
   case CS_REMOVE_PHIS: NIR_PASS(progress, s, nir_opt_remove_phis); break;
   case CS_CONSTANT_FOLDING: NIR_PASS(progress, s, nir_opt_constant_folding); break;
   case CS_DEAD_CF: NIR_PASS(progress, s, nir_opt_dead_cf); break;
   case CS_DCE: NIR_PASS(progress, s, nir_opt_dce); break;
   case CS_CONVERT_TO_LCSSA: nir_convert_to_lcssa(s, true, true); break;
   case CS_DIVERGENCE_ANALYSIS: nir_divergence_analysis(s); break;
   case CS_REMOVE_DEAD_VARIABLES: NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL); break;
   default: abort();
   }
   return progress;
}

static struct cs_scan_source
cs_clone_for_divergence(struct cs_scan *scan, const nir_shader *tmpl)
{
   nir_shader *shader = nir_shader_clone(NULL, tmpl);
   scan->walk = (struct shader_scan){ .shader = shader };
   return (struct cs_scan_source){ .cursor = scan, .shader = shader };
}

struct variant_context {
   struct pectin_nir_cursor cursor;
   struct mfcs_pipeline *p;
   const struct variant_key *key;
   struct variant *v, *next;
   nir_shader *s;
   struct lower_ctx lc;
   uint32_t tex32;
   struct cs_scan scan;
   char *err;
   size_t err_size;
};

/* A single pass borrows the job's workgroup context until all its graph
 * edits have finished. Divergence later uses it on a separate clone. */
static struct wg_context *
cs_workgroup(void *storage, bool entry)
{
   struct variant_context *ctx = storage;
   ctx->scan.workgroup = (struct wg_context){
      .shader = ctx->s, .impl = entry ? nir_shader_get_entrypoint(ctx->s) : NULL,
   };
   return &ctx->scan.workgroup;
}

static void
cs_finish_hoist(void *storage, uint32_t shared)
{
   struct variant_context *ctx = storage;
   ctx->s->info.shared_size = shared;
   nir_progress(true, ctx->scan.workgroup.impl, nir_metadata_none);
   NIR_PASS(_, ctx->s, nir_opt_dce);
}

static void
cs_coarsen_failed(void *storage)
{
   const struct variant_context *ctx = storage;
   const struct variant_key *key = ctx->key;
   snprintf(ctx->lc.err, ctx->lc.err_size, "%s: workgroup coarsening failed (local %ux%ux%u)", ctx->p->name,
            key->local[0], key->local[1], key->local[2]);
}

struct cs_guard {
   nir_builder *builder;
   nir_def *id, *limit;
};
_Static_assert(sizeof(struct cs_guard) == 24 && _Alignof(struct cs_guard) == 8 &&
               offsetof(struct cs_guard, builder) == 0 && offsetof(struct cs_guard, id) == 8 &&
               offsetof(struct cs_guard, limit) == 16, "cs_guard");

static void
cs_begin_guard(void *storage, struct cs_guard *out)
{
   struct wg_context *wg = cs_workgroup(storage, true);
   nir_cf_extract(&wg->extracted, nir_before_impl(wg->impl), nir_after_impl(wg->impl));
   nir_builder *b = &wg->at;
   *b = nir_builder_at(nir_before_impl(wg->impl));
   nir_def *id = nir_load_global_invocation_id(b, 32);
   nir_def *limit = param(b, PARAM_GRID, 3);
   if (!id || !limit)
      abort();
   *out = (struct cs_guard){ b, id, limit };
}

static void
cs_finish_guard(void *storage, nir_def *predicate)
{
   struct variant_context *ctx = storage;
   struct wg_context *wg = &ctx->scan.workgroup;
   nir_push_if(&wg->at, predicate);
   nir_cf_reinsert(&wg->extracted, wg->at.cursor);
   nir_pop_if(&wg->at, NULL);
   nir_progress(true, wg->impl, nir_metadata_none);
}

/* The Rust pass collects all original stores before emitting replacements. */
static void
cs_begin_flushes(void *storage)
{
   struct variant_context *ctx = storage;
   nir_shader *s = ctx->s;
   NIR_PASS(_, s, nir_opt_constant_folding);
   NIR_PASS(_, s, nir_opt_algebraic);
   nir_block *block = nir_start_block(nir_shader_get_entrypoint(s));
   ctx->scan.walk = (struct shader_scan){ .block = block, .instruction = nir_block_first_instr(block) };
}

static nir_intrinsic_instr *
cs_next_flush(void *storage)
{
   struct variant_context *ctx = storage;
   nir_instr *instr;
   while ((instr = scan_next_instruction(&ctx->scan.walk))) {
      if (is_ib_flush(instr))
         return nir_instr_as_intrinsic(instr);
   }
   return NULL;
}

static uint32_t
cs_flush_slot(nir_intrinsic_instr *in)
{
   return nir_src_as_uint(in->src[0]);
}

static void
cs_flush_input(void *storage, nir_intrinsic_instr *in, const struct fmt_desc *format, uint32_t slot,
               uint32_t physical, struct pectin_ib_flush *out)
{
   struct variant_context *ctx = storage;
   nir_builder *b = &ctx->scan.workgroup.at;
   *b = nir_builder_at(nir_before_instr(&in->instr));
   *out = (struct pectin_ib_flush){
      .builder = sample_builder(b, &ctx->lc, format, slot),
      .ops = &ib_ops,
      .dst_size = in->src[1].ssa, .member = in->src[2].ssa,
      .origin = in->src[3].ssa, .lod = in->src[4].ssa,
      .format = nir_intrinsic_format(in),
      .physical = physical, .width = ctx->lc.ib_w,
      .base = ctx->p->info.imageblock_shared_base, .pixel_bytes = ctx->p->info.imageblock_pixel_bytes,
      .coherent = is_parallel_ib_flush(&in->instr),
   };
}

static void
cs_remove_flush(nir_intrinsic_instr *in)
{
   nir_instr_remove(&in->instr);
}

enum { CS_FLUSH_EMPTY, CS_FLUSH_DONE, CS_FLUSH_MISSING, CS_FLUSH_UNSUPPORTED };

static void
cs_finish_flushes(void *storage, uint8_t result, uint32_t slot)
{
   struct variant_context *ctx = storage;
   struct lower_ctx *lc = &ctx->lc;
   if (result == CS_FLUSH_MISSING) {
      snprintf(lc->err, lc->err_size, "texture %u (write): no texture bound or unsupported pixel format", slot);
      lc->failed = true;
   } else if (result == CS_FLUSH_UNSUPPORTED) {
      snprintf(lc->err, lc->err_size, "imageblock flush: unsupported slice format");
      lc->failed = true;
   }
   if (result != CS_FLUSH_DONE)
      return;
   nir_shader *s = ctx->s;
   nir_progress(true, nir_shader_get_entrypoint(s), nir_metadata_none);
   NIR_PASS(_, s, nir_lower_vars_to_ssa);
   NIR_PASS(_, s, nir_opt_dce);
   NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL);
}

struct pectin_cs_passes {
   const struct wg_operations *workgroup;
   const struct ib_hoist_ops *hoisting;
   struct wg_context *(*context)(void *, bool);
   void (*finish_hoist)(void *, uint32_t);
   void (*coarsen_failed)(void *);
   void (*guard)(void *, struct cs_guard *);
   void (*finish_guard)(void *, nir_def *);
   void (*flushes)(void *);
   nir_intrinsic_instr *(*next)(void *);
   uint32_t (*slot)(nir_intrinsic_instr *);
   void (*input)(void *, nir_intrinsic_instr *, const struct fmt_desc *, uint32_t, uint32_t, struct pectin_ib_flush *);
   void (*remove)(nir_intrinsic_instr *);
   void (*finish_flushes)(void *, uint8_t, uint32_t);
};

_Static_assert(sizeof(struct pectin_cs_passes) == 104 && _Alignof(struct pectin_cs_passes) == 8 &&
               offsetof(struct pectin_cs_passes, workgroup) == 0 && offsetof(struct pectin_cs_passes, hoisting) == 8 &&
               offsetof(struct pectin_cs_passes, context) == 16 && offsetof(struct pectin_cs_passes, finish_hoist) == 24 &&
               offsetof(struct pectin_cs_passes, coarsen_failed) == 32 && offsetof(struct pectin_cs_passes, guard) == 40 &&
               offsetof(struct pectin_cs_passes, finish_guard) == 48 && offsetof(struct pectin_cs_passes, flushes) == 56 &&
               offsetof(struct pectin_cs_passes, next) == 64 && offsetof(struct pectin_cs_passes, slot) == 72 &&
               offsetof(struct pectin_cs_passes, input) == 80 && offsetof(struct pectin_cs_passes, remove) == 88 &&
               offsetof(struct pectin_cs_passes, finish_flushes) == 96,
               "pectin_cs_passes");

static const struct pectin_cs_passes cs_passes = {
   .workgroup = &wg_ops, .hoisting = &hoist_ops, .context = cs_workgroup, .finish_hoist = cs_finish_hoist,
   .coarsen_failed = cs_coarsen_failed, .guard = cs_begin_guard, .finish_guard = cs_finish_guard,
   .flushes = cs_begin_flushes, .next = cs_next_flush, .slot = cs_flush_slot, .input = cs_flush_input,
   .remove = cs_remove_flush, .finish_flushes = cs_finish_flushes,
};

#include "compute_pass.h"

static void
apply_variant_step(void *data, struct pectin_cs_step step, uint32_t shared_bytes)
{
   struct variant_context *ctx = data;
   nir_shader *s = ctx->s;
   switch (step.stage) {
   case CS_IMAGE:
      s->info.shared_size = step.image_end;
      break;
   case CS_WORKGROUP: {
      _Static_assert(sizeof(s->info.workgroup_size) == sizeof(step.physical), "Mesa workgroup size ABI");
      memcpy(s->info.workgroup_size, step.physical, sizeof(step.physical));
      break;
   }
   case CS_PLACE: {
      s->info.shared_size = shared_bytes;
      s->info.shared_memory_explicit_layout = true;
      break;
   }
   default:
      abort();
   }
}

/* Every byte participates in lookup, including sampler_key.pad_. */
_Static_assert(sizeof(struct variant_key) == PECTIN_CS_KEY_BYTES && _Alignof(struct variant_key) == 4 &&
               offsetof(struct variant_key, raster_reads) == 0 && offsetof(struct variant_key, local) == 4 &&
               offsetof(struct variant_key, whole) == 16 && offsetof(struct variant_key, bounded) == 28 &&
               offsetof(struct variant_key, coarsened) == 29 && offsetof(struct variant_key, ib_w) == 30 &&
               offsetof(struct variant_key, ib_h) == 32 && offsetof(struct variant_key, tg_len) == 34 &&
               offsetof(struct variant_key, tex_fmt) == 96 && offsetof(struct variant_key, tex_swz) == 112 &&
               offsetof(struct variant_key, smp) == 176, "compute variant key");

static const uint8_t *
cs_next_variant(void *context, bool *compiled)
{
   struct variant_context *ctx = context;
   ctx->v = ctx->next;
   if (!ctx->v)
      return NULL;
   ctx->next = ctx->v->next;
   *compiled = ctx->v->ok;
   return (const uint8_t *)&ctx->v->key;
}

static bool
cs_lower_variant(struct variant_context *ctx, uint32_t forbidden)
{
   struct variant *v = ctx->v;
   const struct variant_key *key = ctx->key;
   struct mfcs_pipeline *p = ctx->p;
   nir_shader *s = ctx->s = nir_shader_clone(NULL, p->tmpl);
   NIR_PASS(_, s, nir_lower_returns);
   _Static_assert(MFCS_MAX_TEXTURES == 16, "compute texture slots");
   ctx->lc = (struct lower_ctx){
      .tex_fmt = key->tex_fmt,
      .tex_swz = key->tex_swz,
      .smp = key->smp,
      .units = v->units,
      .fetches = &v->fetches,
      .nunits = &v->nunits,
      .tex32 = &ctx->tex32,
      .tmu_forbidden_mask = forbidden,
      .max_units = MF_CS_MAX_TEXTURES,
      .ib_w = key->ib_w,
      .ib_h = key->ib_h,
      .local = {key->whole[0], key->whole[1], key->whole[2]},
      .err = ctx->err,
      .err_size = ctx->err_size,
   };
   return true;
}

static void
cs_open_pass(void *context, uint8_t kind, struct pectin_nir_pass *pass)
{
   struct variant_context *ctx = context;
   switch (kind) {
   case PECTIN_NIR_COMPUTE:
      PECTIN_NIR_PASS(pass, &ctx->cursor, ctx->s, false, nir_metadata_none, &ctx->lc);
      break;
   case PECTIN_NIR_PARTIAL:
      PECTIN_NIR_PASS(pass, &ctx->cursor, ctx->s, true, nir_metadata_control_flow, &cs_instructions);
      break;
   case PECTIN_NIR_PLACE:
   case PECTIN_NIR_PACK:
      PECTIN_NIR_PASS(pass, &ctx->cursor, ctx->s, false, nir_metadata_control_flow, &cs_instructions);
      break;
   default: abort();
   }
}

static struct pectin_cs_program
cs_describe_variant(void *context)
{
   const struct variant_context *ctx = context;
   const struct mfcs_pipeline *p = ctx->p;
   const struct variant_key *key = ctx->key;
   const struct pectin_cs_variant variant = {
      .local = {key->local[0], key->local[1], key->local[2]},
      .whole = {key->whole[0], key->whole[1], key->whole[2]},
      .base = p->info.imageblock_shared_base, .pixel_bytes = p->info.imageblock_pixel_bytes,
      .width = key->ib_w, .height = key->ib_h,
      .bounded = key->bounded, .coarsened = key->coarsened,
      .flush = ctx->lc.has_ib_flush, .buffers = p->info.tg_buffer_mask != 0,
   };
   return (struct pectin_cs_program){variant, ctx->s, &ctx->s->info.shared_size};
}

static struct cs_scan_source
cs_divergence_source(void *storage)
{
   struct variant_context *ctx = storage;
   nir_shader *s = ctx->s;
   s->info.num_textures = ctx->v->nunits;
   s->info.num_images = 0;
   s->info.workgroup_size_variable = false;
   nir_validate_shader(s, "mfcs");
   return cs_clone_for_divergence(&ctx->scan, ctx->p->tmpl);
}

static const struct pectin_cs_analysis cs_analysis = {
   .workgroup = &wg_ops, .template_source = cs_template_source, .divergence_source = cs_divergence_source,
   .function = cs_next_function, .access = cs_next_access, .release = ralloc_free,
};

static struct pectin_cs_target
cs_compile_target(void *context, bool uneven)
{
   struct variant_context *ctx = context;
   ctx->v->uneven = uneven;
   return (struct pectin_cs_target){
      .device = &g_dev, .shader = ctx->s, .output = &ctx->v->cp, .log = g_log, .mask = ctx->tex32,
   };
}

static bool
cs_report_variant(struct variant_context *ctx, bool ok)
{
   struct variant *v = ctx->v;
   struct mfcs_pipeline *p = ctx->p;
   const struct variant_key *key = ctx->key;
   v->ok = ok;
   if (!v->ok) {
      snprintf(ctx->err, ctx->err_size, "%s: V3D compile failed (local %ux%ux%u)", p->name,
               key->local[0], key->local[1], key->local[2]);
      logf_("mfcs: %s", ctx->err);
      return false;
   }
   logf_("mfcs: %s variant #%u: local %ux%ux%u%s%s (ib %ux%u, shared %u B, tmu %u) -> %u QPU instructions%s",
         p->name, p->nvariants, key->local[0], key->local[1], key->local[2],
         key->bounded ? " bounded" : "", key->coarsened ? " coarsened" : "",
         key->ib_w, key->ib_h, v->cp.shared_size, v->nunits, v->cp.cs.qpu_count, v->uneven ? ", uneven loops" : "");
   return true;
}

static bool
cs_cache_step(void *context, uint8_t step, uint32_t argument)
{
   struct variant_context *ctx = context;
   struct mfcs_pipeline *p = ctx->p;
   switch (step) {
   case CS_CACHE_PREVIOUS_FAILURE:
      snprintf(ctx->err, ctx->err_size, "%s: this binding/threadgroup combination failed to compile earlier", p->name);
      break;
   case CS_CACHE_INSERT:
      ctx->v = calloc(1, sizeof(*ctx->v));
      if (!ctx->v)
         return false;
      ctx->v->key = *ctx->key;
      ctx->v->next = p->variants;
      p->variants = ctx->v;
      p->nvariants = argument;
      break;
   case CS_CACHE_LOWER:
      return cs_lower_variant(ctx, argument);
   case CS_CACHE_DISCARD:
      ralloc_free(ctx->s);
      if (ctx->lc.failed)
         logf_("mfcs: %s: %s", p->name, ctx->err);
      else
         logf_("mfcs: %s", ctx->err);
      break;
   case CS_CACHE_HAS_SHARED:
      return ctx->s->info.shared_size > 0;
   case CS_CACHE_COMPILE:
      return cs_report_variant(ctx, argument != 0);
   default: abort();
   }
   return true;
}

static void *
cs_variant_pipeline(void *context)
{
   const struct variant_context *ctx = context;
   return &ctx->v->cp;
}

static void
cs_free_variant(void *context)
{
   const struct variant_context *ctx = context;
   free(ctx->v);
}

static const struct pectin_cs_cache_ops cs_cache_ops = {
   .next = cs_next_variant, .perform = cs_cache_step, .describe = cs_describe_variant,
   .apply = apply_variant_step, .cleanup = cs_cleanup_pass, .analysis = &cs_analysis, .passes = &cs_passes,
   .target = cs_compile_target, .open = cs_open_pass,
};

static struct pectin_cs_request
cs_request(struct variant_context *ctx, struct mfcs_pipeline *p, const struct variant_key *key,
           char *err, size_t err_size, struct variant **output)
{
   *ctx = (struct variant_context){.p = p, .key = key, .next = p->variants, .err = err, .err_size = err_size};
   return (struct pectin_cs_request){ctx, &ctx->v, output, p->nvariants, p->exact_tex_mask, p->usage.tex_write_mask};
}

static void
cs_release_variants_locked(struct mfcs_pipeline *p)
{
   struct variant_context ctx = {.p = p, .next = p->variants};
   pectin_cs_retire_variants(&ctx, cs_next_variant, &g_dev, cs_variant_pipeline, cs_free_variant);
}

struct cs_shadow_ref {
   struct shadow_cache_ent *cache_ent;
   struct mf_bo *uncached_bo;
   struct mf_surface dst;
};

struct shadow_request {
   struct mfrp_pass *pass;
   struct cs_shadow_ref *compute;
   char *err;
   size_t err_size;
};

static const struct pectin_shadow_ops shadow_ops;

static void rp_sampler_state(struct mf_texture_binding *tb, struct pectin_sampler_state state);

struct cs_submission {
   struct mfcs_pipeline *pipeline;
   const struct mfcs_bindings *bindings;
   const struct pectin_cs_plan *plan;
   struct variant_context cache;
   struct variant *variants[8];
   struct mf_compute_dispatch *dispatch;
   struct mf_bo *bos;
   struct cs_shadow_ref *shadows;
   char *err;
   size_t err_size;
};

static struct pectin_cs_launch
cs_select_box(void *context, uint32_t index)
{
   const struct cs_submission *job = context;
   struct variant *v = job->variants[index];
   job->dispatch->pipeline = &v->cp;
   return (struct pectin_cs_launch){
      .region = job->plan->boxes[index], .physical = cs_size(v->cp.local_size),
      .us_per_wg = v->us_per_wg, .peak_us = v->peak_us, .uneven = v->uneven,
      .context = job->dispatch, .device = &g_dev, .last_us = rp_last_job_us,
   };
}

static void
cs_record_box(void *context, uint32_t index, struct pectin_cs_result result)
{
   const struct cs_submission *job = context;
   struct variant *v = job->variants[index];
   v->us_per_wg = result.us_per_wg;
   v->peak_us = result.peak_us;
}

static struct pectin_shadow_hold
cs_shadow_hold(void *context, uint32_t index)
{
   const struct cs_submission *job = context;
   struct cs_shadow_ref *ref = &job->shadows[index];
   return (struct pectin_shadow_hold){&ref->cache_ent, &ref->uncached_bo};
}

static void
cs_finish_step(void *context, uint8_t step, uint32_t index, struct pectin_cs_result total)
{
   struct cs_submission *job = context;
   const struct mf_compute_dispatch *d = job->dispatch;
   const uint32_t *whole = job->plan->whole;
   switch (step) {
   case CS_RECORD:
      if (!total.ok)
         snprintf(job->err, job->err_size,
                  "%s: CSD submit failed (kr 0x%x) in slice %u, %ux%ux%u x local %ux%ux%u, %.0f us per group",
                  job->pipeline->name, rp_last_kr(), total.slices, d->all_x, d->all_y, d->all_z,
                  whole[0], whole[1], whole[2], total.us_per_wg);
      break;

   case CS_LOG_DISPATCH:
      logf_("mfcs: %s dispatched %ux%ux%u x local %ux%ux%u (%llu us)%s", job->pipeline->name, d->all_x, d->all_y, d->all_z,
            whole[0], whole[1], whole[2], (unsigned long long)total.us, total.slices > job->plan->count ? " sliced" : "");
      break;
   case CS_LOG_TEXTURE: {
      const struct mfcs_texture *t = &job->bindings->textures[index];
      logf_("mfcs:   texture %u: BO %u va 0x%x+%u %ux%u pitch %u format %u", index, t->handle, t->va,
            t->offset, t->width, t->height, t->pitch, t->pixel_format);
      break;
   }
   case CS_LOG_ERROR:
      logf_("mfcs: %s", job->err);
      break;
   default: abort();
   }
}

void
mfcs_log_failure(const char *what)
{
   logf_("mfcs: FAILED: %s", what);
}

static struct pectin_cs_request
cs_begin_variant(void *context, uint32_t index, const struct variant_key *key)
{
   struct cs_submission *job = context;
   return cs_request(&job->cache, job->pipeline, key, job->err, job->err_size, &job->variants[index]);
}

static struct pectin_cs_resources
cs_resources(void *context)
{
   struct cs_submission *job = context;
   struct mf_compute_dispatch *d = job->dispatch;
   _Static_assert(CS_PARAM_BYTES == 4512 && CS_PARAM_IB == 272 && CS_PARAM_TEX_MIP == 288 &&
                  CS_PARAM_TEX_LAYERS == 4128 && PARAM_TEX == 16, "Rust compute parameter layout");
   _Static_assert(MFCS_MAX_BUFFERS == 31 && MFCS_MAX_TEXTURES == 16 && MFCS_TEX_SSBO_BASE == 32 &&
                  SCRATCH_SIZE == 65536 && CS_ZERO_BYTES == 4096, "Rust compute buffer limits");
   _Static_assert(MF_CS_MAX_TEXTURES == 16, "compute texture view capacity");
   _Static_assert(MFCS_PARAM_UBO == 31 && MF_CS_MAX_UBOS == 32 && MF_CS_MAX_SSBOS == 64,
                  "compute dispatch table lengths");
   _Static_assert(sizeof(struct mf_compute_dispatch) == 2128 && _Alignof(struct mf_compute_dispatch) == 8 &&
                  offsetof(struct mf_compute_dispatch, ubo_bo) == 32 && offsetof(struct mf_compute_dispatch, ubo_offset) == 288 &&
                  offsetof(struct mf_compute_dispatch, ubo_size) == 416 && offsetof(struct mf_compute_dispatch, ssbo_bo) == 544 &&
                  offsetof(struct mf_compute_dispatch, ssbo_offset) == 1056 && offsetof(struct mf_compute_dispatch, ssbo_size) == 1312 &&
                  offsetof(struct mf_compute_dispatch, ssbo_readonly_mask) == 1568 &&
                  offsetof(struct mf_compute_dispatch, textures) == 1576 && offsetof(struct mf_compute_dispatch, num_textures) == 2088 &&
                  offsetof(struct mf_compute_dispatch, all_x) == 2092 && offsetof(struct mf_compute_dispatch, all_y) == 2096 &&
                  offsetof(struct mf_compute_dispatch, all_z) == 2100 && offsetof(struct mf_compute_dispatch, used) == 2112 &&
                  offsetof(struct mf_compute_dispatch, used_count) == 2120 && offsetof(struct mf_compute_dispatch, used_written) == 2124,
                  "mf_compute_dispatch");
   /* The local dimensions and edge flags can differ across boxes. The
    * validated sampler, swizzle and imageblock fields are common to all. */
   const struct variant *v = job->variants[0];
   return (struct pectin_cs_resources){
      .words = g_scratch->map, .grid = job->plan->grid,
      .textures = job->bindings->textures, .buffers = job->bindings->buffers,
      .samplers = v->key.smp, .swizzles = v->key.tex_swz,
      .units = v->units, .fetches = &v->fetches, .count = v->nunits,
      .written = job->pipeline->usage.buf_write_mask, .width = v->key.ib_w, .height = v->key.ib_h,
      .writes_addresses = job->pipeline->info.writes_addresses, .logging = g_log != NULL,
      .dispatch = d, .scratch = g_scratch, .wrappers = job->bos, .error = job->err, .capacity = job->err_size,
   };
}

static void
cs_bind_unit(void *context, uint32_t unit, uint32_t slot, const struct pectin_tmu_binding *binding)
{
   struct cs_submission *job = context;
   if (!binding) {
      const struct rp_unit *un = &job->variants[0]->units[unit];
      snprintf(job->err, job->err_size, "%s: texture %u format unsupported for TMU", job->pipeline->name, un->tex);
      return;
   }
   struct mf_texture_binding *tb = &job->dispatch->textures[unit];
   tb->surface = &job->shadows[slot].dst;
   rp_sampler_state(tb, binding->state);
}

/* Translation initializes the entire AIR record. Only a dynamic memory
 * declaration needs access to Mesa's template shared size. */
static struct pectin_cs_inputs
cs_inputs(void *context)
{
   const struct cs_submission *request = context;
   const struct mf_air_info *info = &request->pipeline->info;
   _Static_assert(MFCS_MAX_TG_BUFFERS == 31 && MFCS_MAX_THREADGROUP_MEMORY == 32768u, "compute memory limits");
   _Static_assert(sizeof(struct mfcs_bindings) == 4904 && _Alignof(struct mfcs_bindings) == 8 &&
                  offsetof(struct mfcs_bindings, buffers) == 0 && offsetof(struct mfcs_bindings, textures) == 1488 &&
                  offsetof(struct mfcs_bindings, samplers) == 4432 && offsetof(struct mfcs_bindings, imageblock_width) == 4752 &&
                  offsetof(struct mfcs_bindings, imageblock_height) == 4756 &&
                  offsetof(struct mfcs_bindings, threadgroup_length) == 4760 &&
                  offsetof(struct mfcs_bindings, used) == 4888 && offsetof(struct mfcs_bindings, used_count) == 4896,
                  "mfcs_bindings");
   return (struct pectin_cs_inputs){
      .block = {0, 0, info->imageblock_min_w, info->imageblock_min_h,
                info->imageblock_pixel_bytes, info->imageblock_shared_base, info->tile_rt_mask},
      .shared = info->tg_buffer_mask ? request->pipeline->tmpl->info.shared_size : 0,
      .mask = info->tg_buffer_mask, .required = info->tg_buffer_size, .inline_count = &info->inline_sampler_count,
      .dimensions = info->texture_dim, .bits = info->inline_sampler_bits,
   };
}

static struct pectin_cs_locked
cs_lock(void *context, const struct pectin_cs_plan *plan)
{
   struct cs_submission *job = context;
   const struct mfcs_pipeline *p = job->pipeline;
   pthread_mutex_lock(&g_lock);
   job->plan = plan;
   /* Joint render/compute dispatch requires disjoint sets of pinned allocations. */
   const bool pending = g_kio_used && __atomic_load_n(&g_kio_used->render_pending, __ATOMIC_RELAXED);
   return (struct pectin_cs_locked){
      .usage = p->usage, .buffers = p->info.buffer_mask, .reads_addresses = p->info.reads_addresses,
      .pending = pending, .queued = pending && g_kio_used->queued_compute,
   };
}

static bool
cs_unlock(void *context)
{
   struct cs_submission *job = context;
   job->plan = NULL;
   pthread_mutex_unlock(&g_lock);
   return job->err[0] != 0;
}

int
mfcs_dispatch(struct mfcs_pipeline *p, const struct mfcs_bindings *bind, const uint32_t tgs[3],
              const uint32_t tpg[3], const uint32_t *grid, char *err, size_t err_size)
{
   err[0] = 0;
   const struct pectin_cs_usage *usage = p && g_ok ? &p->usage : NULL;
   static struct mf_bo bos[MFCS_MAX_BUFFERS + MFCS_MAX_TEXTURES];
   struct mf_compute_dispatch d;
   struct cs_shadow_ref shadows[MF_CS_MAX_TEXTURES] = {0};
   struct cs_submission job = {
      .pipeline = p, .bindings = bind, .dispatch = &d, .bos = bos, .shadows = shadows,
      .err = err, .err_size = err_size,
   };
   struct shadow_request request = {.compute = shadows, .err = err, .err_size = err_size};
   static const struct pectin_cs_launch_ops ops = {
      .select_box = cs_select_box, .record_box = cs_record_box, .finish = cs_finish_step,
   };
   struct pectin_pass_diagnostic reason = {0};
   const bool complete = pectin_cs_dispatch(usage, bind, usage ? p->name : NULL, tgs, tpg, grid, &job,
                                            cs_inputs, _mesa_half_to_float,
                                            cs_lock, cs_unlock, &ops, cs_begin_variant, &cs_cache_ops,
                                            &rp_pending_ops, cs_shadow_hold, cs_resources, &request, &shadow_ops,
                                            cs_bind_unit, &reason);
   if (reason.text[0])
      snprintf(err, err_size, "%s: %s", usage ? p->name : "mfcs", reason.text);
   return complete;
}

/* ======================================================================== *
 * Render pipelines (mfrp). See mfcs.h.
 *
 * NIR UBO index layout of a render variant (both stages share the table the
 * draw binds; QUNIFORM_UBO_ADDR unit = index + 1):
 *    0..30  vertex function [[buffer(n)]]
 *    31     parameter block: texture sizes (vertex slot t, fragment 16 + t)
 *    32..47 vertex function texture memory
 *    48..78 fragment function [[buffer(n)]]
 *    80..95 fragment function texture memory
 * ======================================================================== */

#define RP_UBO_VS_TEX 32
#define RP_UBO_FS_TEX 80
#define RP_NUM_UBOS 96
#define RP_PARAM_BYTES (PARAM_TEX + 16 * 2 * MFCS_MAX_TEXTURES)
_Static_assert(RP_PARAM_BYTES <= RP_MIP_TABLE, "render mip table overlaps the parameter slots");
#define RP_PARAM_BASE_VERTEX PARAM_GRID   /* render stages have no grid: int baseVertex of the draw */

/* Rust drives the render visitors. Mesa owns the graph, variables and metadata. */
_Static_assert(RP_PARAM_BASE_VERTEX == 0, "render parameter offset");

enum { RP_KEEP_OUTPUT, RP_TEMP_OUTPUT, RP_CLEAR_WRITTEN };

#define RP_NUM_SMP (MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS)
_Static_assert(MF_AIR_MAX_INLINE_SAMPLERS == 8, "render stage inline samplers");
#define RP_ZERO_BYTES (16u << 10)
#define RP_MAX_SHADOWS 32

struct rp_stage {
   bool read_only;
   nir_shader *tmpl;
   struct blob packed;
   const struct nir_shader_compiler_options *options;
   struct mf_air_info info;
   uint32_t tex_mask, smp_mask;
   /* fragment: texture slots every access of which can go to the TMU, and the
    * argument samplers used only with such slots (their state is not compiled in) */
   uint32_t tmu_tex_mask, tmu_smp_mask;
   /* fragment: the argument samplers each such slot is sampled with (pectin_texture_canonicalize) */
   uint32_t tmu_tex_smp[MFCS_MAX_TEXTURES];
};

// Full set of resource bindings baked into the vertex shader. Both the
// speculative and final reuse decisions compare this single key.
struct vertex_bindings {
   uint8_t format[MFCS_MAX_TEXTURES];
   uint32_t swizzle[MFCS_MAX_TEXTURES];
   struct sampler_key sampler[RP_NUM_SMP];
};

_Static_assert(sizeof(struct vertex_bindings) == 464 && _Alignof(struct vertex_bindings) == 4 &&
               offsetof(struct vertex_bindings, format) == 0 && offsetof(struct vertex_bindings, swizzle) == 16 &&
               offsetof(struct vertex_bindings, sampler) == 80, "vertex bindings");

struct rp_key {
   /* a vertex function writing [[render_target_array_index]]: 1 + the MF_GS_PRIM_* class of
    * the draw's primitives, which the layer geometry shader takes in; 0: no geometry shader */
   uint8_t layer_prim;
   /* a point draw whose vertex function writes [[point_size]] or whose fragment function reads
    * [[point_coord]]: rp_lower_point_size, FS compiled with is_points; 2 with rp_flip_point_coord */
   uint8_t points;
   uint8_t stencil_step;   /* mfrp_draw_state.stencil_step */
   uint8_t reserved;          /* explicit padding for bytewise comparison */
   uint32_t raster_fragment_mask;
   struct vertex_bindings vertex;
   uint8_t fs_tex[MFCS_MAX_TEXTURES];
   uint32_t fs_swz[MFCS_MAX_TEXTURES];   /* pectin_texture_swizzle; 0 = none */
   struct sampler_key fs_smp[RP_NUM_SMP];
   uint8_t fs_config_size;
   uint8_t fs_config[MFRP_MAX_CONFIG];   /* mfrp_draw_state.fs_config */
   uint8_t fs_values[RP_MAX_FIELDS / 4];   /* two bits for each mfrp_pipeline.field: enum rp_value */
   uint8_t tail[3];
};

_Static_assert(sizeof(struct rp_key) == 1036 && _Alignof(struct rp_key) == 4 &&
               offsetof(struct rp_key, layer_prim) == 0 && offsetof(struct rp_key, points) == 1 &&
               offsetof(struct rp_key, stencil_step) == 2 && offsetof(struct rp_key, raster_fragment_mask) == 4 &&
               offsetof(struct rp_key, vertex) == 8 && offsetof(struct rp_key, fs_tex) == 472 &&
               offsetof(struct rp_key, fs_swz) == 488 && offsetof(struct rp_key, fs_smp) == 552 &&
               offsetof(struct rp_key, fs_config_size) == 936 && offsetof(struct rp_key, fs_config) == 937 &&
               offsetof(struct rp_key, fs_values) == 1001 && offsetof(struct rp_key, tail) == 1033, "render variant key");

struct rp_variant {
   struct rp_key key;
   struct mf_render_pipeline rp;
   struct rp_unit units[MF_MAX_DRAW_TEXTURES];   /* fragment TMU units */
   uint32_t nunits, tex32;
   uint32_t mip_used;   /* mip table slots the stages read (RP_MIP_TABLE): fragment t, vertex 16 + t */
   uint32_t serial;
   enum rp_variant_state state;
   pthread_t runner;   /* who compiles it (RP_V_COMPILING) */
   bool ok;
   char err[256];    /* why it failed */
   struct rp_variant *next;
};

struct mfrp_pipeline {
   char name[160];
   bool qc_fixed_position;
   bool vertex_only;   /* rasterizationEnabled NO */
   struct rp_stage vs, fs;
   bool cacheable;
   uint8_t digest[32];   /* names the translated pair on disk (rp_disk_key), if cacheable */
   struct mfrp_color_desc color[MFRP_MAX_RTS];
   enum mf_format rt_fmt[MFRP_MAX_RTS];
   uint32_t nrt;
   /* rasterSampleCount (1 or 4) and its alpha to coverage / alpha to one (struct mf_fs_ms) */
   uint32_t samples;
   struct mf_fs_ms ms;
   bool opengl, has_sample_mask;
   uint8_t sample_mask;
   float sample_coverage;
   uint8_t topology_class;       /* mfrp_pipeline_desc.topology_class */
   /* vertex attribute records, in attribute-location order */
   uint32_t nattrs;
   uint8_t attr_loc[MFRP_MAX_ATTRS], attr_type[MFRP_MAX_ATTRS], attr_comps[MFRP_MAX_ATTRS];
   uint8_t attr_buf[MFRP_MAX_ATTRS];
   uint32_t attr_off[MFRP_MAX_ATTRS];
   struct mfrp_vertex_layout layout[MFCS_MAX_BUFFERS];
   /* variants, their states and refs: under lock */
   pthread_mutex_t lock;
   pthread_cond_t cond;          /* a variant's compile finished */
   struct rp_variant *variants;
   uint32_t nvariants;
   /* mfrp_draw_state.fs_values: the places a large fragment function reads (written before RP_X_DONE), and under lock
    * the number of versions made for their values and how often draws had values without a version */
   struct rp_field field[RP_MAX_FIELDS];
   uint32_t nfields, nvalue_variants;
   struct rp_wanted wanted[8];
   struct pectin_pipeline_refs refs;
   /* defer_translation: the AIR is translated on a compile thread (xlate under lock; the
    * stages, attributes and texture masks require RP_X_DONE except for atomic read_only
    * queries). ddesc holds the description with its own copies of names and constants. Pipelines
    * with the same description are shared until the last creator releases it. */
   int xlate;                    /* enum rp_xlate */
   pthread_t runner;             /* who translates it (RP_X_RUNNING) */
   struct mfrp_pipeline_desc *ddesc;
   struct mfcs_constants dconst[2];
   char dname[2][128];
   char xlate_err[256];
   struct pectin_pipeline_key share_key;
   struct mfrp_pipeline *share_next;
};

uint32_t
mfcs_pipeline_unsampled_textures(const struct mfcs_pipeline *p)
{
   return pectin_compute_unsampled(p->tmpl, next_texture, p->usage.tex_read_mask);
}

/* Applications and WindowServer keep many specialized PSOs. Retain their
 * immutable translation in Mesa's compact form between variant builds.
 * Pack before publishing RP_X_DONE. Each compiler gets a private reader. */
static bool
rp_pack_template(struct rp_stage *stage)
{
   stage->options = stage->tmpl->options;
   blob_init(&stage->packed);
   nir_serialize(&stage->packed, stage->tmpl, false);
   if (stage->packed.out_of_memory)
      return false;
   ralloc_free(stage->tmpl);
   stage->tmpl = NULL;
   return true;
}

static nir_shader *
rp_clone_template(const struct rp_stage *stage)
{
   struct blob_reader reader;
   blob_reader_init(&reader, stage->packed.data, stage->packed.size);
   return nir_deserialize(NULL, stage->options, &reader);
}

int
mfrp_pipeline_arg_resource(const struct mfrp_pipeline *p, int stage, uint32_t i, struct mfcs_arg_resource *out)
{
   return arg_resource(stage ? &p->fs.info : &p->vs.info, i, out);
}

static const struct pectin_lifetime_ops rp_lifetime_ops;

static struct rp_variant *
rp_lock_device(struct mfrp_pipeline *p)
{
   pthread_mutex_lock(&g_lock);
   return p->variants;
}

static struct pectin_retired_variant
rp_retire_variant(struct rp_variant *v)
{
   return (struct pectin_retired_variant){v->next, &g_dev, v->ok ? &v->rp : NULL};
}

static struct pectin_pipeline_key
rp_drop_stages(struct mfrp_pipeline *p)
{
   ralloc_free(p->vs.tmpl);
   ralloc_free(p->fs.tmpl);
   blob_finish(&p->vs.packed);
   blob_finish(&p->fs.packed);
   free(p->ddesc);
   return p->share_key;
}

static void
rp_finish_release(struct mfrp_pipeline *p)
{
   pthread_cond_destroy(&p->cond);
   pthread_mutex_destroy(&p->lock);
   free(p);
   pthread_mutex_unlock(&g_lock);
}

static uint64_t
rp_now_us(void)
{
   struct timespec ts;
   clock_gettime(CLOCK_MONOTONIC, &ts);
   return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static struct pectin_pipeline_refs *
rp_lock_refs(struct mfrp_pipeline *p, uint8_t *translation)
{
   pthread_mutex_lock(&p->lock);
   if (translation)
      *translation = p->xlate;
   return &p->refs;
}

static void
rp_unlock_refs(struct mfrp_pipeline *p)
{
   pthread_mutex_unlock(&p->lock);
}

static const struct pectin_variant_ops rp_variant_ops;

_Static_assert(sizeof(struct mfrp_linked_function) == sizeof(struct mf_air_linked_function) &&
                  offsetof(struct mfrp_linked_function, bitcode) == offsetof(struct mf_air_linked_function, bitcode) &&
                  offsetof(struct mfrp_linked_function, size) == offsetof(struct mf_air_linked_function, size),
               "mfrp_linked_function mirrors mf_air_linked_function");

/* deferred pipelines with the same description (mfrp_pipeline_desc.defer_translation) */
static pthread_mutex_t g_rp_share_lock = PTHREAD_MUTEX_INITIALIZER;
static struct mfrp_pipeline *g_rp_share;
/* Counters exposed by mfrp_debug_counts. */
static uint64_t g_rp_ntranslations, g_rp_ncompiles;

/* Store the translated stage pair without pointers or descriptor addresses. */
struct rp_disk_pair {
   struct pectin_template_header header;
   struct mf_air_info vs, fs;
};
_Static_assert(sizeof(struct rp_disk_pair) == 1424 && _Alignof(struct rp_disk_pair) == 8 &&
               offsetof(struct rp_disk_pair, header) == 0 && offsetof(struct rp_disk_pair, vs.stage) == 16 &&
               offsetof(struct rp_disk_pair, fs.stage) == 720 && sizeof(((struct mf_air_info *)0)->stage) == 4,
               "AIR cache header");

_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_FRAGMENT == 4 && MF_AIR_MAX_VARYINGS == 32,
               "template stage identifiers and varying limit");

struct rp_templates {
   struct mfrp_pipeline *pipeline;
   struct mf_air_varyings *vary;
   const struct rp_disk_pair *pair;
};

struct rp_translate_context {
   struct mfrp_pipeline *pipeline;
   const struct mfrp_pipeline_desc *desc;
   struct mf_air_varyings vary;
   const struct mf_air_constants *vs_fc, *fs_fc;
   char *err;
   size_t err_size;
   uint64_t start, elapsed;
};
_Static_assert(sizeof(struct mf_air_varyings) == 4100 && _Alignof(struct mf_air_varyings) == 4 &&
               offsetof(struct mf_air_varyings, count) == 0 && offsetof(struct mf_air_varyings, names) == 4 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, set) == 0 && offsetof(struct mf_air_constants, value) == 16,
               "AIR translation inputs");
_Static_assert(sizeof(struct rp_translate_context) == 4168 && _Alignof(struct rp_translate_context) == 8 &&
               offsetof(struct rp_translate_context, pipeline) == 0 && offsetof(struct rp_translate_context, desc) == 8 &&
               offsetof(struct rp_translate_context, vary) == 16 && offsetof(struct rp_translate_context, vs_fc) == 4120 &&
               offsetof(struct rp_translate_context, fs_fc) == 4128 && offsetof(struct rp_translate_context, err) == 4136 &&
               offsetof(struct rp_translate_context, err_size) == 4144 && offsetof(struct rp_translate_context, start) == 4152 &&
               offsetof(struct rp_translate_context, elapsed) == 4160, "AIR translation context");

struct rp_air_cache {
   struct mf_device *device;
   const uint8_t *digest;
};
_Static_assert(sizeof(struct rp_air_cache) == 16 && _Alignof(struct rp_air_cache) == 8 &&
               offsetof(struct rp_air_cache, device) == 0 && offsetof(struct rp_air_cache, digest) == 8,
               "AIR cache key");

struct rp_serialized {
   void *data;
   size_t size;
};
_Static_assert(sizeof(struct rp_serialized) == 16 && _Alignof(struct rp_serialized) == 8 &&
               offsetof(struct rp_serialized, data) == 0 && offsetof(struct rp_serialized, size) == 8,
               "serialized AIR data");

static bool
rp_restore_template(void *data, uint8_t step)
{
   struct rp_templates *ctx = data;
   struct mfrp_pipeline *p = ctx->pipeline;
   const struct rp_disk_pair *pair = ctx->pair;
   switch (step) {
   case RP_TEMPLATE_COPY: {
      const uint8_t *bytes = (const uint8_t *)(pair + 1);
      blob_init(&p->vs.packed);
      blob_init(&p->fs.packed);
      blob_write_bytes(&p->vs.packed, bytes, pair->header.vs_size);
      blob_write_bytes(&p->fs.packed, bytes + pair->header.vs_size, pair->header.fs_size);
      return !p->vs.packed.out_of_memory && !p->fs.packed.out_of_memory;
   }
   case RP_TEMPLATE_CLONE:
      p->vs.info = pair->vs;
      p->fs.info = pair->fs;
      ctx->vary->count = pair->header.varying_count;
      p->vs.options = p->fs.options = mf_nir_options(&g_dev);
      p->vs.tmpl = rp_clone_template(&p->vs);
      p->fs.tmpl = rp_clone_template(&p->fs);
      return p->vs.tmpl && p->fs.tmpl;
   case RP_TEMPLATE_RESET:
      ralloc_free(p->vs.tmpl);
      ralloc_free(p->fs.tmpl);
      memset(&p->vs.info, 0, sizeof(p->vs.info));
      memset(&p->fs.info, 0, sizeof(p->fs.info));
      p->vs.tmpl = p->fs.tmpl = NULL;
      ctx->vary->count = 0;
      blob_finish(&p->vs.packed);
      blob_finish(&p->fs.packed);
      blob_init(&p->vs.packed);
      blob_init(&p->fs.packed);
      return true;
   default: return false;
   }
}

static bool
rp_restore_pair(struct rp_translate_context *ctx, const struct rp_disk_pair *pair, uint8_t step)
{
   struct rp_templates templates = {ctx->pipeline, &ctx->vary, pair};
   return rp_restore_template(&templates, step);
}

static void
rp_packed_sizes(struct mfrp_pipeline *p, size_t sizes[2])
{
   sizes[0] = p->vs.packed.size;
   sizes[1] = p->fs.packed.size;
}

static struct rp_serialized
rp_serialize_pair(struct mfrp_pipeline *p, struct pectin_template_header header)
{
   struct rp_disk_pair pair;
   pair.header = header;
   /* Preserve the initialized object representations, including internal padding. */
   memcpy(&pair.vs, &p->vs.info, sizeof(pair.vs));
   memcpy(&pair.fs, &p->fs.info, sizeof(pair.fs));
   struct blob data;
   blob_init(&data);
   blob_write_bytes(&data, &pair, sizeof(pair));
   blob_write_bytes(&data, p->vs.packed.data, pair.header.vs_size);
   blob_write_bytes(&data, p->fs.packed.data, pair.header.fs_size);
   if (data.out_of_memory) {
      blob_finish(&data);
      return (struct rp_serialized){0};
   }
   /* blob_init uses realloc storage. Transfer it without an extra trim. */
   return (struct rp_serialized){data.data, data.size};
}

/* A Metal render pipeline without a fragment function still tests and writes
 * depth and stencil and leaves the colour attachments alone. V3D always runs a
 * fragment shader, so it gets one that writes nothing, as v3dv does. */
static nir_shader *
rp_null_fs(struct mf_air_info *info)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "null_fragment");
   memset(info, 0, sizeof(*info));
   info->stage = MESA_SHADER_FRAGMENT;
   return b.shader;
}

/* rasterizationEnabled NO: the vertex function runs for what it writes to buffers. Every vertex is
 * put outside the view volume, so the binner drops the primitives. */
static void
rp_outside_view(nir_shader *vs)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(vs);
   nir_variable *pos = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_POS);
   if (!pos) {
      pos = nir_variable_create(vs, nir_var_shader_out, glsl_vec4_type(), "air.position");
      pos->data.location = VARYING_SLOT_POS;
      vs->info.outputs_written |= VARYING_BIT_POS;
   }
   nir_builder b = nir_builder_at(nir_after_impl(impl));
   nir_store_var(&b, pos, nir_imm_vec4(&b, -3.0f, -3.0f, -3.0f, 1.0f), 0xf);
   nir_progress(true, impl, nir_metadata_control_flow);
}

static bool
rp_float_input(const struct mfrp_pipeline *p, uint8_t loc)
{
   nir_variable *input = nir_find_variable_with_location(p->vs.tmpl, nir_var_shader_in, VERT_ATTRIB_GENERIC0 + loc);
   return input && glsl_get_base_type(input->type) == GLSL_TYPE_FLOAT;
}

static void
rp_append_attribute(struct mfrp_pipeline *p, const struct mfrp_pipeline_desc *d,
                    uint8_t loc, uint8_t type, uint8_t components)
{
   const unsigned n = p->nattrs++;
   p->attr_loc[n] = loc;
   p->attr_type[n] = type;
   p->attr_comps[n] = components;
   p->attr_buf[n] = d->attr[loc].buffer;
   p->attr_off[n] = d->attr[loc].offset;
}

struct rp_validation {
   struct pectin_shader_inputs stages;
   uint32_t samples, arguments[2];
   bool addresses[2];
};
_Static_assert(sizeof(struct rp_validation) == 36 && _Alignof(struct rp_validation) == 4 &&
               offsetof(struct rp_validation, stages) == 0 && offsetof(struct rp_validation, samples) == 20 &&
               offsetof(struct rp_validation, arguments) == 24 && offsetof(struct rp_validation, addresses) == 32,
               "pipeline validation");

static struct rp_validation
rp_shader_inputs(const struct rp_translate_context *ctx)
{
   const struct mfrp_pipeline *p = ctx->pipeline;
   const struct pectin_shader_inputs stages = {
      .vertex_inputs = p->vs.info.vertex_input_mask,
      .fetch = p->fs.info.fb_fetch_mask,
      .outputs = p->fs.info.render_target_mask,
      .vertex = p->vs.info.stage == MESA_SHADER_VERTEX,
      .fragment = p->fs.info.stage == MESA_SHADER_FRAGMENT,
      .deferred = ctx->desc->defer_translation,
      .alpha_to_coverage = p->ms.alpha_to_coverage,
      .alpha_to_one = p->ms.alpha_to_one,
   };
   return (struct rp_validation){
      .stages = stages, .samples = p->samples,
      .arguments = {p->vs.info.arg_resource_count, p->fs.info.arg_resource_count},
      .addresses = {p->vs.info.reads_addresses, p->fs.info.reads_addresses},
   };
}

static bool
rp_report_inputs(const struct rp_translate_context *ctx, struct pectin_input_status status)
{
   const struct mfrp_pipeline *p = ctx->pipeline;
   const struct mfrp_pipeline_desc *d = ctx->desc;
   char *err = ctx->err;
   size_t err_size = ctx->err_size;
   const unsigned i = status.index;
   switch (status.error) {
   case PECTIN_INPUT_READY:
      return true;
   case PECTIN_INPUT_WRONG_STAGES:
      snprintf(err, err_size, "%s / %s are not a vertex and a fragment function", d->vs_name, d->fs_name);
      break;
   case PECTIN_INPUT_INDIRECT_RESOURCES:
      snprintf(err, err_size, "%s: textures or addresses in an argument buffer", p->name);
      break;
   case PECTIN_INPUT_MISSING_COLOR:
      snprintf(err, err_size, "%s reads colour attachment %u, which the pipeline does not have", d->fs_name, i);
      break;
   case PECTIN_INPUT_ALPHA_OUTPUTS:
      snprintf(err, err_size, "%s: alpha to coverage with alpha to one and more than one colour output is not "
               "supported", d->fs_name);
      break;
   case PECTIN_INPUT_MULTISAMPLE_FETCH:
      snprintf(err, err_size, "%s reads colour attachments (framebuffer fetch) in a 4x multisampled pipeline, "
               "which is not supported", d->fs_name);
      break;
   case PECTIN_INPUT_MISSING_DESCRIPTOR:
      snprintf(err, err_size, "%s has [[stage_in]] attributes but the pipeline has no vertex descriptor", d->vs_name);
      break;
   case PECTIN_INPUT_UNSUPPORTED_FORMAT:
      snprintf(err, err_size, "vertex attribute %u: format %u is not supported", i, d->attr[i].format);
      break;
   case PECTIN_INPUT_CONSTANT_STEP:
      snprintf(err, err_size, "vertex attribute %u: constant step function is not supported", i);
      break;
   }
   return false;
}

static void
rp_vertex_digest(const struct mfrp_pipeline_desc *d, uint8_t digest[32])
{
   struct mesa_blake3 hash;
   _mesa_blake3_init(&hash);
   _mesa_blake3_update(&hash, d->vs_bitcode, d->vs_size);
   _mesa_blake3_final(&hash, digest);
}

struct rp_inspection {
   nir_shader *vertex, *fragment;
   bool *fixed;
   uint32_t buffers;
   uint8_t first;
   uint32_t textures[2], samplers[2];
};
_Static_assert(sizeof(struct rp_inspection) == 48 && _Alignof(struct rp_inspection) == 8 &&
               offsetof(struct rp_inspection, vertex) == 0 && offsetof(struct rp_inspection, fragment) == 8 &&
               offsetof(struct rp_inspection, fixed) == 16 && offsetof(struct rp_inspection, buffers) == 24 &&
               offsetof(struct rp_inspection, first) == 28 && offsetof(struct rp_inspection, textures) == 32 &&
               offsetof(struct rp_inspection, samplers) == 40, "template inspection");

static struct rp_inspection
rp_inspect_templates(struct mfrp_pipeline *p)
{
   return (struct rp_inspection){
      p->vs.tmpl, p->fs.tmpl, &p->qc_fixed_position, p->vs.info.buffer_mask, p->nattrs ? p->attr_loc[0] : UINT8_MAX,
      {p->vs.tex_mask, p->fs.tex_mask}, {p->vs.smp_mask, p->fs.smp_mask},
   };
}

static void
rp_publish_masks(const struct rp_translate_context *ctx, const struct pectin_texture_usage *vs,
                 const struct pectin_texture_usage *fs, const struct pectin_texture_usage *tmu)
{
   struct mfrp_pipeline *p = ctx->pipeline;
   p->vs.tex_mask = vs->textures;
   p->vs.smp_mask = vs->samplers;
   p->fs.tex_mask = fs->textures;
   p->fs.smp_mask = fs->samplers;
   p->fs.tmu_tex_mask = tmu->tmu_textures;
   p->fs.tmu_smp_mask = tmu->tmu_samplers;
   memcpy(p->fs.tmu_tex_smp, tmu->pairs, sizeof(tmu->pairs));
   logf_("mfrp: pipeline %s: VS %u / FS %u LLVM instructions, %u varyings, RTs %u, buffers vs 0x%x fs 0x%x, "
         "textures vs 0x%x fs 0x%x, fb fetch 0x%x, attributes %u (AIR translated in %llu ms)", p->name,
         p->vs.info.instructions, p->fs.info.instructions, ctx->vary.count, p->nrt, p->vs.info.buffer_mask,
         p->fs.info.buffer_mask, p->vs.tex_mask, p->fs.tex_mask, p->fs.info.fb_fetch_mask, p->nattrs,
         (unsigned long long)(ctx->elapsed / 1000));
}

static struct pectin_air_stage
rp_air_stage(const struct rp_translate_context *ctx, bool fragment)
{
   struct mfrp_pipeline *p = ctx->pipeline;
   const struct mfrp_pipeline_desc *d = ctx->desc;
   if (fragment)
      return (struct pectin_air_stage){ &g_dev, d->fs_bitcode, d->fs_size, d->fs_name, ctx->fs_fc, d->fs_linked,
                                       d->fs_linked_count, false, &p->fs.info, &p->fs.tmpl, ctx->err, ctx->err_size };
   return (struct pectin_air_stage){ &g_dev, d->vs_bitcode, d->vs_size, d->vs_name, ctx->vs_fc, d->vs_linked,
                                    d->vs_linked_count, false, &p->vs.info, &p->vs.tmpl, ctx->err, ctx->err_size };
}

static bool
rp_translate_step(struct rp_translate_context *ctx, uint8_t step)
{
   struct mfrp_pipeline *p = ctx->pipeline;
   switch (step) {
   case RP_TEMPLATE_HIT:
      logf_("mfrp: AIR disk hit %s", p->name);
      return true;
   case RP_TEMPLATE_LOCK:
      pthread_mutex_lock(&g_front_lock);
      return true;
   case RP_TEMPLATE_NULL_FRAGMENT:
      p->fs.tmpl = rp_null_fs(&p->fs.info);
      return p->fs.tmpl != NULL;
   case RP_TEMPLATE_UNLOCK:
      pthread_mutex_unlock(&g_front_lock);
      return true;
   case RP_TEMPLATE_STAGES_READY:
      ctx->elapsed = rp_now_us() - ctx->start;
      return p->vs.tmpl && p->fs.tmpl;
   case RP_TEMPLATE_VALIDATE:
   case RP_TEMPLATE_VALIDATE_VERTEX_ONLY:
      p->vertex_only = step == RP_TEMPLATE_VALIDATE_VERTEX_ONLY;
      if (p->vertex_only)
         rp_outside_view(p->vs.tmpl);
      return true;
   case RP_TEMPLATE_INSPECT:
      /* WindowServer can query these two flags before translation is published.
       * Each is written once. Neither grants access to the rest of the stage. */
      __atomic_store_n(&p->vs.read_only, !p->vs.tmpl->info.writes_memory, __ATOMIC_RELAXED);
      __atomic_store_n(&p->fs.read_only, !p->fs.tmpl->info.writes_memory, __ATOMIC_RELAXED);
      return true;
   case RP_TEMPLATE_RELEASE:
      ralloc_free(p->vs.tmpl);
      ralloc_free(p->fs.tmpl);
      p->vs.tmpl = p->fs.tmpl = NULL;
      return true;
   case RP_TEMPLATE_PACK_VS: return rp_pack_template(&p->vs);
   case RP_TEMPLATE_PACK_FS: return rp_pack_template(&p->fs);
   case RP_TEMPLATE_PACK_FAILED:
      snprintf(ctx->err, ctx->err_size, "out of memory storing translated shader");
      return true;
   default: return false;
   }
}

static uint64_t
rp_translation_start(struct mfrp_pipeline *p)
{
   const uint64_t start = rp_now_us();
   p->cacheable = false;
   return start;
}

static const struct pectin_creation_ops rp_creation_ops;

struct rp_create_context {
   const struct mfrp_pipeline_desc *desc;
   struct mfrp_pipeline_desc vertex_only;
   struct mfrp_pipeline *pipeline;
   char *err;
   size_t err_size;
};

static struct pectin_template_source
rp_create_source(void *data)
{
   const struct rp_create_context *ctx = data;
   __atomic_fetch_add(&g_rp_ntranslations, 1, __ATOMIC_RELAXED);
   return (struct pectin_template_source){ctx->pipeline, ctx->desc, ctx->err, ctx->err_size};
}

static bool
rp_create_step(void *data, uint8_t step, const struct pectin_samples *samples,
               const struct pectin_color_plan *plan)
{
   struct rp_create_context *ctx = data;
   const struct mfrp_pipeline_desc *d = ctx->desc;
   struct mfrp_pipeline *p = ctx->pipeline;
   char *err = ctx->err;
   size_t err_size = ctx->err_size;
   switch (step) {
   case RP_CREATE_VERTEX_ONLY:
      ctx->vertex_only = *d;
      ctx->vertex_only.fs_bitcode = NULL;
      ctx->desc = &ctx->vertex_only;
      return true;
   case RP_CREATE_BAD_SAMPLES:
      snprintf(err, err_size, "%u samples per pixel: V3D rasterises 1 or 4 (rasterSampleCount)", d->sample_count);
      return true;
   case RP_CREATE_ALLOCATE:
      ctx->pipeline = p = calloc(1, sizeof(*p));
      if (!p) {
         snprintf(err, err_size, "out of memory");
         return false;
      }
      snprintf(p->name, sizeof(p->name), "%s+%s", d->vs_name, d->fs_bitcode ? d->fs_name : "-");
      pthread_mutex_init(&p->lock, NULL);
      pthread_cond_init(&p->cond, NULL);
      p->samples = samples->count;
      p->ms.msaa = samples->msaa;
      p->topology_class = d->topology_class;
      p->ms.alpha_to_coverage = samples->coverage;
      p->ms.alpha_to_one = d->alpha_to_one != 0;
      p->ms.logic_op = d->logic_op;
      p->opengl = d->opengl;
      p->has_sample_mask = samples->mask;
      p->sample_mask = d->sample_mask;
      p->sample_coverage = d->sample_coverage;
      return true;
   case RP_CREATE_COLORS: {
      if (plan->error != PECTIN_COLOR_OK) {
         const unsigned i = plan->failed;
         if (plan->error == PECTIN_COLOR_FORMAT)
            snprintf(err, err_size, "colour attachment %u: pixel format %u is not supported as a render target", i,
                     d->color[i].pixel_format);
         else if (plan->error == PECTIN_COLOR_XR)
            snprintf(err, err_size, "BGR10_XR requires single-sample colour 0 without fixed blending or alpha-to-one");
         else
            snprintf(err, err_size, "colour attachment %u: unknown blend factor or operation", i);
         return false;
      }
      p->nrt = plan->count;
      p->ms.software_blend = plan->software;
      memcpy(p->color, plan->colors, sizeof(plan->colors));
      memcpy(p->rt_fmt, plan->formats, sizeof(plan->formats));
      memcpy(p->ms.blend, plan->blends, sizeof(plan->blends));
      memcpy(p->layout, d->layout, sizeof(p->layout));
      return true;
   }
   case RP_CREATE_REJECT_LINKED:
      snprintf(err, err_size, "linked functions are not taken with deferred translation");
      return true;
   case RP_CREATE_FREE:
      free(p);
      return true;
   case RP_CREATE_DESTROY:
      logf_("mfrp: pipeline %s refused: %s", p->name, err);
      return true;
   default: return false;
   }
}

struct mfrp_pipeline *
mfrp_pipeline_create(const struct mfrp_pipeline_desc *d, char *err, size_t err_size)
{
   err[0] = 0;
   if (!g_ok) {
      snprintf(err, err_size, "GPU back end not initialised");
      return NULL;
   }
   struct rp_create_context ctx = { .desc = d, .err = err, .err_size = err_size };
   return pectin_render_create(d, &ctx, &rp_creation_ops);
}

void
mfrp_pipeline_destroy(struct mfrp_pipeline *p)
{
   if (p)
      pectin_pipeline_release(&rp_lifetime_ops, p, p->share_key.b != NULL);
}

static struct mfrp_pipeline **
rp_lock_registry(void)
{
   pthread_mutex_lock(&g_rp_share_lock);
   return &g_rp_share;
}

static void
rp_unlock_registry(void)
{
   pthread_mutex_unlock(&g_rp_share_lock);
}

struct rp_fragment {
   struct pectin_nir_cursor cursor;
   const struct mfrp_pipeline *p;
   const struct rp_key *key;
   struct rp_stage stage;
   uint8_t digest[32];
   struct shader_scan scan;
};

_Static_assert(NIR_MAX_VEC_COMPONENTS == 16 && sizeof(nir_const_value) == 8, "fragment constants");

static bool
rp_fragment_load(const nir_intrinsic_instr *in, struct pectin_fragment_load *load)
{
   if (in->intrinsic != nir_intrinsic_load_ubo || !nir_src_is_const(in->src[0]) || !nir_src_is_const(in->src[1]))
      return false;
   *load = (struct pectin_fragment_load){
      nir_src_as_uint(in->src[0]), nir_src_as_uint(in->src[1]), in->def.bit_size, in->def.num_components,
   };
   return true;
}

#include "fragment_pass.h"

static struct rp_air_cache
rp_configuration_digest(void *data)
{
   struct rp_fragment *ctx = data;
   struct mesa_blake3 h;
   _mesa_blake3_init(&h);
   _mesa_blake3_update(&h, "configuration", 13);
   _mesa_blake3_update(&h, ctx->p->digest, sizeof(ctx->p->digest));
   _mesa_blake3_update(&h, ctx->key->fs_config, ctx->key->fs_config_size);
   _mesa_blake3_final(&h, ctx->digest);
   return (struct rp_air_cache){&g_dev, ctx->digest};
}

static void
rp_deserialize_fragment(void *data, const uint8_t *bytes, size_t n)
{
   struct rp_fragment *ctx = data;
   struct blob_reader reader;
   blob_reader_init(&reader, bytes, n);
   ctx->stage.tmpl = nir_deserialize(NULL, ctx->p->fs.options, &reader);
}

static struct rp_serialized
rp_packed_fragment(void *data)
{
   const struct rp_fragment *ctx = data;
   return (struct rp_serialized){ctx->stage.packed.data, ctx->stage.packed.size};
}

static bool
rp_fragment_step(void *data, uint8_t step)
{
   struct rp_fragment *ctx = data;
   struct rp_stage *stage = &ctx->stage;
   nir_shader *s = stage->tmpl;
   bool progress = false;
   switch (step) {
   case RP_FS_CLONE:
      stage->tmpl = rp_clone_template(&ctx->p->fs);
      NIR_PASS(_, stage->tmpl, nir_lower_returns);
      break;
   case RP_FS_CONSTANT_FOLDING: NIR_PASS(progress, s, nir_opt_constant_folding); break;
   case RP_FS_DEAD_CF: NIR_PASS(progress, s, nir_opt_dead_cf); break;
   case RP_FS_REMOVE_PHIS: NIR_PASS(progress, s, nir_opt_remove_phis); break;
   case RP_FS_COPY_PROP: NIR_PASS(progress, s, nir_opt_copy_prop); break;
   case RP_FS_DCE: NIR_PASS(progress, s, nir_opt_dce); break;
   case RP_FS_ALGEBRAIC: NIR_PASS(progress, s, nir_opt_algebraic); break;
   case RP_FS_CSE: NIR_PASS(progress, s, nir_opt_cse); break;
   case RP_FS_PACK:
      return rp_pack_template(stage);
   case RP_FS_STORE:
      stage->tmpl = rp_clone_template(stage);
      break;
   case RP_FS_FINISH:
      blob_finish(&stage->packed);
      break;
   }
   return progress;
}

#ifndef RP_LARGE_FUNCTION
#define RP_LARGE_FUNCTION 250   /* LLVM instructions */
#endif

/* Rewrite constant indices even when the byte offset is dynamic. */
static void
rp_remap_fs_buffers(nir_shader *s, const uint32_t remap[MFCS_MAX_BUFFERS])
{
   nir_foreach_function_impl(impl, s) {
      nir_builder b = nir_builder_create(impl);
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type != nir_instr_type_intrinsic)
               continue;
            nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
            if (in->intrinsic != nir_intrinsic_load_ubo || !nir_src_is_const(in->src[0]))
               continue;
            const uint32_t idx = nir_src_as_uint(in->src[0]);
            if (idx >= MFCS_MAX_BUFFERS)
               continue;
            const uint32_t ubo = remap[idx];
            if (ubo == idx)
               continue;
            b.cursor = nir_before_instr(instr);
            nir_src_rewrite(&in->src[0], nir_imm_int(&b, (int)ubo));
         }
      }
      nir_progress(true, impl, nir_metadata_control_flow);
   }
}

struct rp_cs_job {
   struct pectin_vertex_work work;
   struct mf_shader cs;
};

struct rp_vs_job {
   struct pectin_vertex_work work;
   const nir_shader *vs;
   struct mf_fs_inputs in;
   pthread_t t;
   bool started;
   struct mf_shader out;
};

static bool rp_thread_start(pthread_t *t, void *(*fn)(void *), void *arg, bool detached);

static const struct pectin_lender_ops rp_lenders;

static const struct rp_key *
rp_variant_key(const struct rp_variant *v)
{
   return &v->key;
}

static const struct mf_render_pipeline *
rp_lender_pipeline(const struct rp_variant *v)
{
   return &v->rp;
}

static bool
rp_predict_vertex(void *storage, const struct mf_fs_inputs *in, uint8_t step)
{
   struct rp_vs_job *j = storage;
   switch (step) {
   case RP_PREDICT_START:
      j->in = *in;
      j->work = (struct pectin_vertex_work){
         .dev = &g_dev, .source = nir_shader_clone(NULL, j->vs), .prediction = &j->in,
         .output = &j->out, .log = g_log, .now = rp_now_us,
      };
      return rp_thread_start(&j->t, pectin_compile_vertex_worker, &j->work, false);
   case RP_PREDICT_FREE:
      ralloc_free(j->work.source);
      j->work.source = NULL;
      return true;
   default: return false;
   }
}

/* 8 MiB: the compiler recurses over the shader's control flow (as
 * v3d_compile's own strategy threads) */
static bool
rp_thread_start(pthread_t *t, void *(*fn)(void *), void *arg, bool detached)
{
   pthread_attr_t attr;
   if (pthread_attr_init(&attr) != 0)
      return false;
   pthread_attr_setstacksize(&attr, 8u << 20);
   /* background compiles of predicted variants use idle CPU only: a draw
    * that needs another variant compiles it on its own thread, at its own
    * QoS, ahead of them */
   if (detached)
      pthread_attr_set_qos_class_np(&attr, QOS_CLASS_UTILITY, 0);
   else
      /* Inherit the compile thread’s QoS so helpers cannot outrank WindowServer. */
      pthread_attr_set_qos_class_np(&attr, qos_class_self(), 0);
   if (detached)
      pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
   const bool ok = pthread_create(t, &attr, fn, arg) == 0;
   pthread_attr_destroy(&attr);
   return ok;
}

/* Metal BGR10_XR uses B:G:R in bits 0:10:20 and has no alpha.
 * Use a single uint tile word. The AIR template stays format-independent
 * for disk caching. Specialize its clone before V3D lowers shader I/O. */

#include "render_pass.h"

struct rp_compile_job {
   struct rp_render_source source;
   struct pectin_nir_cursor cursor;
   struct lower_ctx lower;
   struct mfrp_pipeline *p;
   struct rp_variant *v;
   nir_shader *fs, *vs;
   struct mf_fs_ms ms;
   struct rp_cs_job coordinate;
   pthread_t coordinate_thread;
   struct rp_vs_job vertex;
   uint64_t start, fs_us, vs_us, t0;
   struct rp_fragment fragment;
   nir_builder attributes;
   nir_variable *point_size, *position, *stencil;
   unsigned point_bits;
};

static struct pectin_fragment_target
rp_fragment_target(void *storage, bool layered)
{
   struct rp_compile_job *job = storage;
   struct mfrp_pipeline *p = job->p;
   struct rp_variant *v = job->v;
   if (!layered)
      job->vertex.vs = job->vs;
   return (struct pectin_fragment_target){
      .fragment = { &g_dev, job->fs, p->attr_comps, p->rt_fmt, &job->ms, &v->rp, g_log,
                    p->nattrs, p->nrt, v->tex32 },
      .vertex = &job->vertex, .started = &job->vertex.started, .elapsed = &job->fs_us,
   };
}

struct rp_attribute_input {
   struct pectin_nir_alu alu;
   nir_def *value;
};

_Static_assert(sizeof(struct rp_attribute_input) == 24 && _Alignof(struct rp_attribute_input) == 8 &&
               offsetof(struct rp_attribute_input, alu) == 0 && offsetof(struct rp_attribute_input, value) == 16,
               "rp_attribute_input");

static bool
rp_begin_point(void *storage, struct rp_attribute_input *input)
{
   struct rp_compile_job *job = storage;
   nir_variable *ps = nir_find_variable_with_location(job->vs, nir_var_shader_out, VARYING_SLOT_PSIZ);
   nir_variable *pos = nir_find_variable_with_location(job->vs, nir_var_shader_out, VARYING_SLOT_POS);
   if (!ps || !pos || !glsl_type_is_scalar(ps->type) || glsl_get_vector_elements(pos->type) != 4 ||
       glsl_get_bit_size(pos->type) != 32)
      return false;
   job->point_size = ps;
   job->position = pos;
   job->attributes = nir_builder_at(nir_after_impl(nir_shader_get_entrypoint(job->vs)));
   nir_builder *b = &job->attributes;
   nir_def *size = nir_load_var(b, ps);
   if (!size)
      abort();
   job->point_bits = size->bit_size;
   if (job->point_bits != 32)
      size = nir_f2f32(b, size);
   if (!size)
      abort();
   *input = (struct rp_attribute_input){ nir_alu_builder(b), size };
   return true;
}

static nir_def *
rp_store_point_size(void *storage, nir_def *size)
{
   struct rp_compile_job *job = storage;
   nir_builder *b = &job->attributes;
   const unsigned bits = job->point_bits;
   nir_store_var(b, job->point_size, bits != 32 ? nir_f2fN(b, size, bits) : size, 0x1);
   nir_def *position = nir_load_var(b, job->position);
   if (!position)
      abort();
   return position;
}

static void
rp_store_position(void *storage, nir_def *position)
{
   struct rp_compile_job *job = storage;
   nir_store_var(&job->attributes, job->position, position, 0xf);
   nir_progress(true, job->attributes.impl, nir_metadata_control_flow);
}

static bool
rp_begin_stencil(void *storage, bool discard, struct rp_attribute_input *input)
{
   struct rp_compile_job *job = storage;
   job->stencil = nir_find_variable_with_location(job->fs, nir_var_shader_out, FRAG_RESULT_STENCIL);
   if (!discard || !job->stencil)
      return false;
   job->attributes = nir_builder_at(nir_after_impl(nir_shader_get_entrypoint(job->fs)));
   nir_builder *b = &job->attributes;
   nir_def *value = nir_load_var(b, job->stencil);
   if (!value)
      abort();
   *input = (struct rp_attribute_input){ nir_alu_builder(b), value };
   return true;
}

static void
rp_finish_stencil(void *storage, nir_def *discard, const uint8_t actions[2][2])
{
   struct rp_compile_job *job = storage;
   nir_shader *fs = job->fs;
   if (discard) {
      nir_demote_if(&job->attributes, discard);
      fs->info.fs.uses_discard = true;
   }
   nir_foreach_shader_out_variable_safe(out, fs) {
      const uint8_t action = actions[out == job->stencil][out->data.location == FRAG_RESULT_SAMPLE_MASK];
      if (action == RP_KEEP_OUTPUT)
         continue;
      out->data.mode = nir_var_shader_temp;
      if (action == RP_CLEAR_WRITTEN)
         fs->info.outputs_written &= ~BITFIELD64_BIT(out->data.location);
   }
   nir_progress(true, nir_shader_get_entrypoint(fs), nir_metadata_control_flow);
   nir_fixup_deref_modes(fs);
   NIR_PASS(_, fs, nir_lower_global_vars_to_local);
   NIR_PASS(_, fs, nir_lower_vars_to_ssa);
}

struct pectin_attribute_ops {
   bool (*point)(void *, struct rp_attribute_input *);
   nir_def *(*size)(void *, nir_def *);
   void (*position)(void *, nir_def *);
   bool (*stencil)(void *, bool, struct rp_attribute_input *);
   void (*finish)(void *, nir_def *, const uint8_t [2][2]);
};

_Static_assert(sizeof(struct pectin_attribute_ops) == 40 && _Alignof(struct pectin_attribute_ops) == 8 &&
               offsetof(struct pectin_attribute_ops, point) == 0 && offsetof(struct pectin_attribute_ops, size) == 8 &&
               offsetof(struct pectin_attribute_ops, position) == 16 && offsetof(struct pectin_attribute_ops, stencil) == 24 &&
               offsetof(struct pectin_attribute_ops, finish) == 32, "pectin_attribute_ops");

static const struct pectin_attribute_ops rp_attribute_ops = {
   .point = rp_begin_point, .size = rp_store_point_size, .position = rp_store_position,
   .stencil = rp_begin_stencil, .finish = rp_finish_stencil,
};

struct rp_fragment_source {
   void *context;
   struct rp_field (*fields)[RP_MAX_FIELDS];
   uint32_t *count;
   uint32_t instructions, threshold;
   bool cacheable;
};

_Static_assert(sizeof(struct rp_fragment_source) == 40 && _Alignof(struct rp_fragment_source) == 8 &&
               offsetof(struct rp_fragment_source, context) == 0 && offsetof(struct rp_fragment_source, fields) == 8 &&
               offsetof(struct rp_fragment_source, count) == 16 && offsetof(struct rp_fragment_source, instructions) == 24 &&
               offsetof(struct rp_fragment_source, threshold) == 28 && offsetof(struct rp_fragment_source, cacheable) == 32,
               "rp_fragment_source");

static struct rp_fragment_source
rp_begin_fragment(void *storage, struct mfrp_pipeline *p, const struct rp_variant *v)
{
   /* Field discovery can precede the first compile on this stack. */
   struct rp_compile_job *job = storage;
   job->fragment = (struct rp_fragment){ .p = p, .key = v ? &v->key : NULL };
   return (struct rp_fragment_source){
      &job->fragment, &p->field, &p->nfields, p->fs.info.instructions, RP_LARGE_FUNCTION, p->cacheable,
   };
}

static bool
rp_next_fragment_load(void *context, struct pectin_fragment_load *load)
{
   struct rp_fragment *ctx = context;
   struct shader_scan *scan = &ctx->scan;
   scan->shader = ctx->stage.tmpl;
   do {
      nir_instr *instr;
      while ((instr = scan_next_instruction(scan))) {
         if (instr->type == nir_instr_type_intrinsic && rp_fragment_load(nir_instr_as_intrinsic(instr), load))
            return true;
      }
   } while (scan_next_function(scan));
   return false;
}

static void
rp_release_fields(void *context)
{
   struct rp_fragment *ctx = context;
   ralloc_free(ctx->stage.tmpl);
}

static void
rp_install_fragment(void *storage, const uint32_t remap[MFCS_MAX_BUFFERS])
{
   struct rp_compile_job *job = storage;
   job->fs = job->fragment.stage.tmpl;
   rp_remap_fs_buffers(job->fs, remap);
}

struct pectin_fragment_ops {
   struct rp_fragment_source (*begin)(void *, struct mfrp_pipeline *, const struct rp_variant *);
   bool (*apply)(void *, uint8_t);
   bool (*next)(void *, struct pectin_fragment_load *);
   void (*release)(void *);
   void (*install)(void *, const uint32_t [MFCS_MAX_BUFFERS]);
   struct rp_air_cache (*digest)(void *);
   void (*deserialize)(void *, const uint8_t *, size_t);
   struct rp_serialized (*packed)(void *);
   void (*open)(void *, uint8_t, struct pectin_nir_pass *);
};

_Static_assert(sizeof(struct pectin_fragment_ops) == 72 && _Alignof(struct pectin_fragment_ops) == 8 &&
               offsetof(struct pectin_fragment_ops, begin) == 0 && offsetof(struct pectin_fragment_ops, apply) == 8 &&
               offsetof(struct pectin_fragment_ops, next) == 16 && offsetof(struct pectin_fragment_ops, release) == 24 &&
               offsetof(struct pectin_fragment_ops, install) == 32 && offsetof(struct pectin_fragment_ops, digest) == 40 &&
               offsetof(struct pectin_fragment_ops, deserialize) == 48 && offsetof(struct pectin_fragment_ops, packed) == 56 &&
               offsetof(struct pectin_fragment_ops, open) == 64,
               "pectin_fragment_ops");

static const struct pectin_fragment_ops rp_fragment_ops = {
   .begin = rp_begin_fragment, .apply = rp_fragment_step, .next = rp_next_fragment_load,
   .release = rp_release_fields, .install = rp_install_fragment,
   .open = rp_open_fragment, .digest = rp_configuration_digest, .deserialize = rp_deserialize_fragment, .packed = rp_packed_fragment,
};

static void
rp_vertex_prepared(void *storage)
{
   struct rp_compile_job *job = storage;
   job->ms = job->p->ms;
   job->ms.points = job->v->key.points;
   job->ms.clip_distances = job->vs->info.clip_distance_array_size;
}

static void
rp_vertex_mismatch(void *storage)
{
   const struct rp_compile_job *job = storage;
   logf_("mfrp: %s variant #%u: FS inputs differ from the predicted ones, VS compiled again",
         job->p->name, job->v->serial);
}

static struct pectin_vertex_target
rp_vertex_target(void *storage)
{
   struct rp_compile_job *job = storage;
   return (struct pectin_vertex_target){
      .stages = {&g_dev, &job->vs, &job->coordinate.cs, &job->vertex.out, &job->v->rp, g_log},
      .coordinate = &job->coordinate.work, .start = &job->start,
      .prepared = rp_vertex_prepared, .mismatch = rp_vertex_mismatch,
   };
}

static void
rp_open_pass(void *context, uint8_t kind, struct pectin_nir_pass *pass)
{
   struct rp_compile_job *job = context;
   struct rp_variant *v = job->v;
   const struct rp_key *key = &v->key;
   switch (kind) {
   case PECTIN_NIR_FRAGMENT:
      job->lower = (struct lower_ctx){
         .tex_fmt = key->fs_tex, .tex_swz = key->fs_swz, .smp = key->fs_smp, .ubo = true, .unbound_zero = true,
         .units = v->units, .nunits = &v->nunits, .tex32 = &v->tex32, .mip_used = &v->mip_used, .mip_slot_base = 0,
         .tmu_forbidden_mask = key->raster_fragment_mask, .tex_mem_base = RP_UBO_FS_TEX,
         .tex_param_base = MFCS_MAX_TEXTURES, .err = v->err, .err_size = sizeof(v->err),
      };
      PECTIN_NIR_PASS(pass, &job->cursor, job->fs, false, nir_metadata_none, &job->lower);
      break;
   case PECTIN_NIR_VERTEX:
      job->lower = (struct lower_ctx){
         .tex_fmt = key->vertex.format, .tex_swz = key->vertex.swizzle, .smp = key->vertex.sampler,
         .ubo = true, .unbound_zero = true, .mip_used = &v->mip_used, .mip_slot_base = MFCS_MAX_TEXTURES,
         .tex_mem_base = RP_UBO_VS_TEX, .tex_param_base = 0, .err = v->err, .err_size = sizeof(v->err),
      };
      PECTIN_NIR_PASS(pass, &job->cursor, job->vs, false, nir_metadata_none, &job->lower);
      break;
   case PECTIN_NIR_XR:
      job->source = (struct rp_render_source){ &rp_render_ops, job->p->color[0].write_mask };
      PECTIN_NIR_PASS(pass, &job->cursor, job->fs, true, nir_metadata_control_flow, &job->source);
      break;
   case PECTIN_NIR_POINT:
      job->source = (struct rp_render_source){ .ops = &rp_render_ops };
      PECTIN_NIR_PASS(pass, &job->cursor, job->fs, true, nir_metadata_control_flow, &job->source);
      break;
   case PECTIN_NIR_BASE:
      job->source = (struct rp_render_source){ .ops = &rp_render_ops };
      PECTIN_NIR_PASS(pass, &job->cursor, job->vs, true, nir_metadata_control_flow, &job->source);
      break;
   default: abort();
   }
}

static bool
rp_compile_step(void *context, uint8_t step, uint8_t primitive)
{
   struct rp_compile_job *job = context;
   struct mfrp_pipeline *p = job->p;
   switch (step) {
   case RP_CLEAN_XR:
      NIR_PASS(_, job->fs, nir_opt_dce);
      NIR_PASS(_, job->fs, nir_remove_dead_variables, nir_var_shader_out, NULL);
      break;
   case RP_VALIDATE_FS:
      job->fs->info.num_textures = 0;
      job->fs->info.num_images = 0;
      nir_validate_shader(job->fs, "mfrp fs");
      break;
   case RP_CLONE_VS:
      job->vs = rp_clone_template(&p->vs);
      NIR_PASS(_, job->vs, nir_lower_returns);
      break;
   case RP_PREPARE_VS:
      job->vs->info.num_textures = 0;
      job->vs->info.num_images = 0;
      nir_validate_shader(job->vs, "mfrp vs");
      break;
   case RP_FREE_FS: ralloc_free(job->fs); break;
   case RP_FREE_VS: ralloc_free(job->vs); break;
   case RP_START_CS:
      job->coordinate.work = (struct pectin_vertex_work){
         .dev = &g_dev, .source = nir_shader_clone(NULL, job->vs), .output = &job->coordinate.cs,
         .log = g_log, .now = rp_now_us,
      };
      return rp_thread_start(&job->coordinate_thread, pectin_compile_vertex_worker, &job->coordinate.work, false);
   case RP_JOIN_CS:
      pthread_join(job->coordinate_thread, NULL);
      return job->coordinate.work.ok;
   case RP_VS_STARTED: return job->vertex.started;
   case RP_JOIN_VS:
      pthread_join(job->vertex.t, NULL);
      return job->vertex.work.ok;
   case RP_STOP_VS_TIMER: job->vs_us = rp_now_us() - job->start; break;
   default: return false;
   }
   return true;
}

/* The caller owns this compiling variant until both workers have joined and
 * it publishes the finished result under the pipeline lock. */

static struct pectin_compile_options
rp_begin_compile(void *storage, struct mfrp_pipeline *p, struct rp_variant *v)
{
   __atomic_fetch_add(&g_rp_ncompiles, 1, __ATOMIC_RELAXED);
   const struct rp_key *key = &v->key;
   struct rp_compile_job *job = storage;
   *job = (struct rp_compile_job){ .p = p, .v = v, .t0 = rp_now_us() };
   return (struct pectin_compile_options){
      .layer = key->layer_prim, .points = key->points, .stencil = p->fs.info.writes_stencil,
      .targets = p->nrt, .first = p->rt_fmt[0], .outputs = p->fs.info.render_target_mask,
   };
}

static void
rp_report_compile(void *storage, uint8_t result)
{
   const struct rp_compile_job *job = storage;
   struct mfrp_pipeline *p = job->p;
   struct rp_variant *v = job->v;
   const struct rp_key *key = &v->key;
   const uint64_t t0 = job->t0;
   switch (result) {
   case RP_INVALID_XR:
      snprintf(v->err, sizeof(v->err), "BGR10_XR requires a floating RGB or RGBA colour");
      return;
   case RP_LOWER_FAILED:
      logf_("mfrp: %s: %s", p->name, v->err);
      return;
   case RP_COMPILE_FAILED:
   case RP_LAYER_FAILED:
      snprintf(v->err, sizeof(v->err), "%s: %s", p->name, result == RP_LAYER_FAILED
               ? "V3D compile of the layered vertex stage failed" : "V3D compile failed");
      logf_("mfrp: %s", v->err);
      return;
   case RP_LAYERED:
      logf_("mfrp: %s variant #%u%s: VS %u, layer GS %u (%s), FS %u QPU instructions (%llu ms: FS %llu)", p->name,
            v->serial, key->points ? " (points)" : "", v->rp.vs.qpu_count, v->rp.gs.qpu_count,
            key->layer_prim == 1 ? "points" : key->layer_prim == 2 ? "lines" : "triangles", v->rp.fs.qpu_count,
            (unsigned long long)((rp_now_us() - t0) / 1000), (unsigned long long)(job->fs_us / 1000));
      return;
   }
   logf_("mfrp: %s variant #%u%s: VS %u%s, FS %u QPU instructions, spill %u bytes/thread, %u TMU units "
         "(%llu ms: FS %llu, CS %llu alongside, VS %llu%s)", p->name, v->serial, key->points ? " (points)" : "",
         v->rp.vs.qpu_count,
         result == RP_BORROWED ? " (shared)" : "", v->rp.fs.qpu_count, v->rp.spill_size_per_thread, v->nunits,
         (unsigned long long)((rp_now_us() - t0) / 1000), (unsigned long long)(job->fs_us / 1000),
         (unsigned long long)(job->coordinate.work.elapsed / 1000),
         (unsigned long long)((result == RP_PARALLEL ? job->vertex.work.elapsed : job->vs_us) / 1000),
         result == RP_PARALLEL ? " alongside" : "");
}

static void
rp_translating_locked(struct mfrp_pipeline *p)
{
   p->xlate = RP_X_RUNNING;
   p->runner = pthread_self();
}

/* Waits until something about p changes. The runner may be a compile thread, which gives way to all other work,
 * so it gets the caller's priority for that long. A thread without a QoS class has a fixed one that no class
 * reaches: WindowServer's drawing threads. */
static void
rp_wait_locked(struct mfrp_pipeline *p, pthread_t runner)
{
   const qos_class_t own = qos_class_self();
   pthread_override_t raised = pthread_override_qos_class_start_np(
      runner, own == QOS_CLASS_UNSPECIFIED ? QOS_CLASS_USER_INTERACTIVE : own, 0);
   pthread_cond_wait(&p->cond, &p->lock);
   if (raised)
      pthread_override_qos_class_end_np(raised);
}

/* Compile v, which the caller has just moved to RP_V_COMPILING, and publish
 * the result. */

/* Allocation copies the native key and records the compiling thread.
 * Rust inserts the record and assigns the next serial under the lock. */
static struct rp_variant *
rp_allocate_variant(const struct rp_key *key, uint8_t state)
{
   struct rp_variant *v = calloc(1, sizeof(*v));
   if (v) {
      v->key = *key;
      v->state = state;
      v->runner = pthread_self();
   }
   return v;
}

struct rp_variant_request {
   struct mfrp_pipeline *p;
   const struct rp_key *key;
   struct rp_variant *v;
   char *err;
   size_t err_size;
   uint64_t wait_start;
};

_Static_assert(sizeof(struct rp_variant_request) == 48 && _Alignof(struct rp_variant_request) == 8 &&
               offsetof(struct rp_variant_request, p) == 0 &&
               offsetof(struct rp_variant_request, key) == 8 &&
               offsetof(struct rp_variant_request, v) == 16 &&
               offsetof(struct rp_variant_request, err) == 24 &&
               offsetof(struct rp_variant_request, err_size) == 32 &&
               offsetof(struct rp_variant_request, wait_start) == 40, "rp_variant_request");

static bool
rp_check_variant(const struct rp_variant_request *job)
{
   const struct rp_variant *v = job->v;
   if (!v->ok)
      snprintf(job->err, job->err_size, "%s", v->err[0] ? v->err : "variant failed to compile");
   return v->ok;
}

static bool
rp_variant_step(void *data, uint8_t step)
{
   struct rp_variant_request *job = data;
   struct mfrp_pipeline *p = job->p;
   struct rp_variant *v = job->v;
   switch (step) {
   case RP_TAKE_VARIANT:
      v->state = RP_V_COMPILING;
      v->runner = pthread_self();
      return true;
   case RP_RELEASE_VARIANT:
      v->state = RP_V_DONE;
      v->ok = false;
      snprintf(v->err, sizeof(v->err), "%s: released before it was compiled", p->name);
      return true;
   case RP_BEGIN_WAIT:
      job->wait_start = rp_now_us();
      return true;
   case RP_WAIT_VARIANT:
      rp_wait_locked(p, v->runner);
      return v->state == RP_V_DONE;
   case RP_END_WAIT:
      logf_("mfrp: %s: waited %llu ms for its compile", p->name,
            (unsigned long long)((rp_now_us() - job->wait_start) / 1000));
      return true;
   case RP_UNLOCK_PIPELINE:
      pthread_mutex_unlock(&p->lock);
      return true;

   case RP_RELOCK_PIPELINE:
      pthread_mutex_lock(&p->lock);
      return true;
   case RP_CHECK_VARIANT:
      return rp_check_variant(job);
   case RP_VARIANT_OOM:
      snprintf(job->err, job->err_size, "out of memory");
      return false;
   default: abort();
   }
}

/* ---- background compiles ---------------------------------------------------- */

static pthread_mutex_t g_rpq_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_rpq_cond = PTHREAD_COND_INITIALIZER;
static struct pectin_compile_queue g_rpq;
static unsigned g_rpq_threads, g_rpq_idle;

static int
rp_active_cpus(void)
{
   int ncpu = 0;
   size_t len = sizeof(ncpu);
   return sysctlbyname("hw.activecpu", &ncpu, &len, NULL, 0) == 0 ? ncpu : 0;
}

static void
rp_wait_job(void)
{
   pthread_cond_wait(&g_rpq_cond, &g_rpq_lock);
}

static void *
rp_compile_worker(void *arg)
{
   (void)arg;
   struct rp_compile_job work;
   pectin_pipeline_worker(&rp_variant_ops, &rp_lifetime_ops, &work, &g_rpq_idle, rp_wait_job);
}

static bool
rp_start_compile_worker(void)
{
   pthread_t t;
   return rp_thread_start(&t, rp_compile_worker, NULL, true);
}

static uint32_t
rp_lock_jobs(void)
{
   pthread_mutex_lock(&g_rpq_lock);
   return g_rpq_idle;
}

static void
rp_unlock_jobs(bool signal)
{
   if (signal)
      pthread_cond_signal(&g_rpq_cond);
   pthread_mutex_unlock(&g_rpq_lock);
}

static struct rp_job *
rp_allocate_job(struct mfrp_pipeline *p)
{
   struct rp_job *job = calloc(1, sizeof(*job));
   if (job)
      job->p = p;
   return job;
}

static void
rp_no_compile_thread(struct mfrp_pipeline *p, bool variant)
{
   logf_("mfrp: %s: no compile thread, %s at its first draw", p->name, variant ? "compiled" : "translated");
}

static void
rp_free_job(struct rp_job *job)
{
   free(job);
}

/* ---- deferred translation ------------------------------------------------ */

struct rp_translation {
   struct mfrp_pipeline *p;
   char err[256];
};

_Static_assert(sizeof(struct rp_translation) == 264 && _Alignof(struct rp_translation) == 8 &&
               offsetof(struct rp_translation, p) == 0 &&
               offsetof(struct rp_translation, err) == 8, "rp_translation");

static bool
rp_translation_step(void *data, uint8_t step)
{
   struct rp_translation *job = data;
   struct mfrp_pipeline *p = job->p;
   switch (step) {
   case RP_DISCARD_TEMPLATES:
      logf_("mfrp: pipeline %s refused: %s", p->name, job->err);
      ralloc_free(p->vs.tmpl);
      ralloc_free(p->fs.tmpl);
      p->vs.tmpl = p->fs.tmpl = NULL;
      return true;
   case RP_PUBLISH_FAILURE:
   case RP_PUBLISH_SUCCESS:
      pthread_mutex_lock(&p->lock);
      p->xlate = step == RP_PUBLISH_SUCCESS ? RP_X_DONE : RP_X_FAILED;
      if (step == RP_PUBLISH_FAILURE)
         snprintf(p->xlate_err, sizeof(p->xlate_err), "%s", job->err[0] ? job->err : "the AIR does not translate");
      pthread_cond_broadcast(&p->cond);
      pthread_mutex_unlock(&p->lock);
      return true;

   default: abort();
   }
}

static uint8_t
rp_advance_translation(void *data, uint8_t action)
{
   struct mfrp_pipeline *p = data;
   if (action == RP_RUN) {
      rp_translating_locked(p);
   } else if (action == RP_RESET) {
      p->xlate = RP_X_PENDING;
   } else {
      rp_wait_locked(p, p->runner);
   }
   return p->xlate;
}

static bool
rp_ensure_translated(struct mfrp_pipeline *p, char *err, size_t err_size)
{
   struct rp_compile_job work;
   return pectin_pipeline_ensure(&rp_variant_ops, p, err, err_size, &work);
}

uint32_t
mfrp_pipeline_unsampled_textures(struct mfrp_pipeline *p, int stage)
{
   struct rp_compile_job work;
   return pectin_pipeline_unsampled(&rp_variant_ops, p, stage != 0, &work);
}

static struct rp_air_cache
rp_disk_digest(const struct rp_translate_context *ctx, const struct pectin_pipeline_key *key)
{
   const struct mfrp_pipeline_desc *d = ctx->desc;
   struct mesa_blake3 b;
   _mesa_blake3_init(&b);
   _mesa_blake3_update(&b, key->b, key->n);
   _mesa_blake3_update(&b, d->vs_bitcode, d->vs_size);
   _mesa_blake3_update(&b, d->fs_bitcode, d->fs_size);
   _mesa_blake3_final(&b, ctx->pipeline->digest);
   ctx->pipeline->cacheable = true;
   return (struct rp_air_cache){&g_dev, ctx->pipeline->digest};
}

static struct pectin_fresh_pipeline
rp_fresh_pipeline(void *data)
{
   const struct rp_create_context *ctx = data;
   struct mfrp_pipeline *p = ctx->pipeline;
   return (struct pectin_fresh_pipeline){p, &p->refs, &p->dname, &p->dconst};
}

static struct mfrp_pipeline_desc *
rp_reserve_descriptor(void *data, bool valid)
{
   const struct rp_create_context *ctx = data;
   struct mfrp_pipeline *p = ctx->pipeline;
   if (valid)
      p->ddesc = malloc(sizeof(*p->ddesc));
   if (!p->ddesc)
      snprintf(ctx->err, ctx->err_size, "out of memory");
   return p->ddesc;
}

/* The translation context, shaders and key stay live only for the duration
 * of the corresponding synchronous operations. No graph is published here. */
struct pectin_template_ops {
   uint64_t (*begin)(struct mfrp_pipeline *);
   bool (*apply)(struct rp_translate_context *, uint8_t);
   struct rp_air_cache (*digest)(const struct rp_translate_context *, const struct pectin_pipeline_key *);
   bool (*restore)(struct rp_translate_context *, const struct rp_disk_pair *, uint8_t);
   void (*release)(void *);
   void (*sizes)(struct mfrp_pipeline *, size_t [2]);
   struct rp_serialized (*serialize)(struct mfrp_pipeline *, struct pectin_template_header);
   struct rp_validation (*inputs)(const struct rp_translate_context *);
   bool (*float_input)(const struct mfrp_pipeline *, uint8_t);
   void (*append)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, uint8_t, uint8_t, uint8_t);
   bool (*report)(const struct rp_translate_context *, struct pectin_input_status);
   struct rp_inspection (*inspect)(struct mfrp_pipeline *);
   void (*hash)(const struct mfrp_pipeline_desc *, uint8_t [32]);
   pectin_next_texture next_texture;
   void (*publish)(const struct rp_translate_context *, const struct pectin_texture_usage *,
                   const struct pectin_texture_usage *, const struct pectin_texture_usage *);
   struct pectin_air_stage (*stage)(const struct rp_translate_context *, bool);
};
_Static_assert(sizeof(struct pectin_template_ops) == 128 && _Alignof(struct pectin_template_ops) == 8 &&
               offsetof(struct pectin_template_ops, begin) == 0 && offsetof(struct pectin_template_ops, apply) == 8 &&
               offsetof(struct pectin_template_ops, digest) == 16 && offsetof(struct pectin_template_ops, restore) == 24 &&
               offsetof(struct pectin_template_ops, release) == 32 && offsetof(struct pectin_template_ops, sizes) == 40 &&
               offsetof(struct pectin_template_ops, serialize) == 48 && offsetof(struct pectin_template_ops, inputs) == 56 &&
               offsetof(struct pectin_template_ops, float_input) == 64 &&
               offsetof(struct pectin_template_ops, append) == 72 && offsetof(struct pectin_template_ops, report) == 80 &&
               offsetof(struct pectin_template_ops, inspect) == 88 && offsetof(struct pectin_template_ops, hash) == 96 &&
               offsetof(struct pectin_template_ops, next_texture) == 104 && offsetof(struct pectin_template_ops, publish) == 112 &&
               offsetof(struct pectin_template_ops, stage) == 120, "template operations");

static const struct pectin_template_ops rp_template_ops = {
   .begin = rp_translation_start, .apply = rp_translate_step, .digest = rp_disk_digest,
   .restore = rp_restore_pair, .release = free,
   .sizes = rp_packed_sizes, .serialize = rp_serialize_pair, .inputs = rp_shader_inputs,
   .float_input = rp_float_input, .append = rp_append_attribute,
   .report = rp_report_inputs, .inspect = rp_inspect_templates, .hash = rp_vertex_digest,
   .next_texture = next_texture, .publish = rp_publish_masks, .stage = rp_air_stage,
};

static const struct pectin_creation_ops rp_creation_ops = {
   .lifetime = &rp_lifetime_ops, .apply = rp_create_step, .fresh = rp_fresh_pipeline,
   .reserve = rp_reserve_descriptor,
   .source = rp_create_source, .templates = &rp_template_ops,
};

static struct pectin_pipeline_fields
rp_pipeline_fields(struct mfrp_pipeline *p)
{
   return (struct pectin_pipeline_fields){&p->share_next, &p->share_key, &p->xlate, &p->variants, &p->nvariants};
}

static struct pectin_variant_fields
rp_variant_fields(struct rp_variant *v)
{
   return (struct pectin_variant_fields){&v->next, &v->key, &v->state, &v->ok, &v->serial};
}

static void
rp_notify_compiled(struct mfrp_pipeline *p)
{
   pthread_cond_broadcast(&p->cond);
}

static const struct pectin_pipeline_jobs rp_pipeline_jobs = {
   .queue = &g_rpq, .threads = &g_rpq_threads, .lock = rp_lock_jobs, .unlock = rp_unlock_jobs,
   .active = rp_active_cpus, .start = rp_start_compile_worker,
   .allocate = rp_allocate_job, .allocate_variant = rp_allocate_variant, .pipeline = rp_pipeline_fields,
   .log = rp_no_compile_thread, .free = rp_free_job,
   .variant = rp_variant_fields, .notify = rp_notify_compiled,
   .lock_refs = rp_lock_refs, .unlock_refs = rp_unlock_refs,
};

static const struct pectin_lifetime_ops rp_lifetime_ops = {
   .jobs = &rp_pipeline_jobs, .pending = &rp_pending_ops,
   .lock_registry = rp_lock_registry, .unlock_registry = rp_unlock_registry,
   .lock_device = rp_lock_device, .retire = rp_retire_variant, .free_variant = free,
   .drop_stages = rp_drop_stages, .finish = rp_finish_release,
};

unsigned
mfrp_cancel_background(void)
{
   const unsigned n = pectin_cancel_background(&rp_lifetime_ops);
   if (n)
      logf_("mfrp: %u background translations / compiles cancelled", n);
   return n;
}

static uint8_t
rp_next_variant_state(const void **cursor)
{
   const struct rp_variant *v = *cursor;
   if (!v)
      return RP_V_MISSING;
   *cursor = v->next;
   return v->state;
}

uint32_t
mfrp_debug_pipeline_state(struct mfrp_pipeline *p, int *translated)
{
   pthread_mutex_lock(&p->lock);
   const uint32_t n = pectin_pipeline_status(p->xlate, p->variants, rp_next_variant_state, translated);
   pthread_mutex_unlock(&p->lock);
   return n;
}

void
mfrp_debug_counts(uint64_t *translations, uint64_t *compiles, uint32_t *queued, uint32_t *threads)
{
   if (translations)
      *translations = __atomic_load_n(&g_rp_ntranslations, __ATOMIC_RELAXED);
   if (compiles)
      *compiles = __atomic_load_n(&g_rp_ncompiles, __ATOMIC_RELAXED);
   if (queued) {
      pthread_mutex_lock(&g_rpq_lock);
      const uint32_t n = pectin_compile_pending(&g_rpq);
      pthread_mutex_unlock(&g_rpq_lock);
      *queued = n;
   }
   if (threads) {
      pthread_mutex_lock(&g_rpq_lock);
      *threads = g_rpq_threads;
      pthread_mutex_unlock(&g_rpq_lock);
   }
}

static struct pectin_shader_io
rp_shader_io(const struct mfrp_pipeline *p)
{
   return (struct pectin_shader_io){
      .writes_layer = p->vs.info.writes_layer,
      .writes_point_size = p->vs.info.writes_point_size,
      .reads_point_coord = p->fs.info.reads_point_coord,
   };
}

int
mfrp_can_join(struct mfrp_pipeline *p)
{
   pthread_mutex_lock(&p->lock);
   /* Translation writes stage fields outside the lock until publication. */
   const bool ok = p->xlate == RP_X_DONE &&
                   pectin_render_can_join(p->qc_fixed_position, mfrp_pipeline_writes_memory(p),
                                          p->vs.tex_mask, p->fs.tex_mask);
   pthread_mutex_unlock(&p->lock);
   return ok;
}

static struct pectin_key_stage
rp_key_stage(const struct rp_stage *stage, const struct mfrp_stage_bindings *bindings)
{
   return (struct pectin_key_stage){
      .tex_mask = stage->tex_mask, .smp_mask = stage->smp_mask, .inline_count = stage->info.inline_sampler_count,
      .dimensions = stage->info.texture_dim, .inline_bits = stage->info.inline_sampler_bits,
      .textures = bindings->textures, .samplers = bindings->samplers,
   };
}

static struct pectin_variant_shader
rp_variant_shader(const struct mfrp_pipeline *p)
{
   return (struct pectin_variant_shader){
      .io = rp_shader_io(p), .topology = p->topology_class, .vertex_only = p->vertex_only,
      .vs_tex = p->vs.tex_mask, .vs_smp = p->vs.smp_mask, .fs_tex = p->fs.tex_mask, .fs_smp = p->fs.smp_mask,
      .tmu_tex = p->fs.tmu_tex_mask, .tmu_smp = p->fs.tmu_smp_mask, .texture_samplers = p->fs.tmu_tex_smp,
   };
}

static struct mfcs_texture *
rp_prediction_bindings(void **storage)
{
   struct mfrp_stage_bindings *stages = calloc(2, sizeof(*stages));
   *storage = stages;
   return stages ? stages[1].textures : NULL;
}

static uint32_t
rp_variant_stages(const struct mfrp_pipeline *p, const struct mfrp_draw_state *st, void *storage,
                  struct pectin_key_stage *out)
{
   const struct mfrp_stage_bindings *stages = storage;
   out[0] = rp_key_stage(&p->vs, st ? &st->vs : &stages[0]);
   out[1] = rp_key_stage(&p->fs, st ? &st->fs : &stages[1]);
   return st ? st->raster_fragment_mask : 0;
}

static struct pectin_variant_config
rp_variant_config(const struct mfrp_draw_state *st)
{
   return (struct pectin_variant_config){
      .bytes = st->fs_config, .size = st->fs_config_size, .stencil = st->stencil_step,
   };
}

static struct pectin_variant_values
rp_variant_values(struct mfrp_pipeline *p, const struct mfrp_draw_state *st)
{
   return (struct pectin_variant_values){
      .fields = p->field, .buffers = st->fs.buffers, .count = p->nfields, .enabled = st->fs_values,
      .wanted = p->wanted, .versions = &p->nvalue_variants,
   };
}

static void
rp_variant_error(const struct mfrp_pipeline *p, char *err, size_t err_size, bool fragment,
                 const struct pectin_pass_diagnostic *reason, uint8_t primitive)
{
   if (reason)
      snprintf(err, err_size, "%s: %s %s", p->name, fragment ? "fragment" : "vertex", reason->text);
   else
      snprintf(err, err_size, "primitive type %u is not supported", primitive);
}

static struct pectin_template_source
rp_worker_source(void *data)
{
   struct rp_translation *job = data;
   __atomic_fetch_add(&g_rp_ntranslations, 1, __ATOMIC_RELAXED);
   return (struct pectin_template_source){job->p, job->p->ddesc, job->err, sizeof(job->err)};
}

static void
rp_translation_error(const struct mfrp_pipeline *p, char *err, size_t err_size)
{
   snprintf(err, err_size, "%s", p->xlate_err);
}

/* Polling can inspect the published list and enqueue a copy of a missing
 * key. It has no access to the compiler, wait or translation callbacks. */
static const struct pectin_variant_lookup rp_variant_lookup = {
   .jobs = &rp_pipeline_jobs, .shader = rp_variant_shader, .stages = rp_variant_stages,
   .half_to_float = _mesa_half_to_float, .config = rp_variant_config, .report = rp_variant_error,
   .check = rp_check_variant,
};

static const struct pectin_lender_ops rp_lenders = {
   .lookup = &rp_variant_lookup, .key = rp_variant_key, .pipeline = rp_lender_pipeline,
   .predict = rp_predict_vertex, .target = rp_fragment_target, .now = rp_now_us,
};

static const struct pectin_variant_ops rp_variant_ops = {
   .lenders = &rp_lenders, .prediction = rp_prediction_bindings, .free_prediction = free,
   .values = rp_variant_values, .request = rp_variant_step,
   .begin = rp_begin_compile, .compile = rp_compile_step, .vertex = rp_vertex_target, .report_compile = rp_report_compile,
   .advance = rp_advance_translation, .source = rp_worker_source,
   .translate = rp_translation_step, .failure = rp_translation_error, .templates = &rp_template_ops,
   .fragments = &rp_fragment_ops, .attributes = &rp_attribute_ops, .open = rp_open_pass,
};

/* Whether the variant a draw with 'st' needs is compiled (1), still being or
 * waiting to be compiled (0: its compile is queued now if nobody started it),
 * or failed to compile (-1, the reason in err). A caller that must not wait
 * (WindowServer's frame) asks before mfrp_draw, which would compile it on the
 * spot or wait for it. With no compile thread a queued variant is compiled
 * at its draw: 1. */
int
mfrp_draw_ready(const struct mfrp_draw_state *st, char *err, size_t err_size)
{
   err[0] = 0;
   struct mfrp_pipeline *p = st->pipeline;
   if (!p) {
      snprintf(err, err_size, "draw without a pipeline");
      return -1;
   }
   pthread_mutex_lock(&p->lock);
   const uint8_t translation = p->xlate;
   if (translation == RP_X_FAILED)
      snprintf(err, err_size, "%s", p->xlate_err);
   pthread_mutex_unlock(&p->lock);
   return pectin_pipeline_ready(&rp_variant_lookup, p, translation, st, err, err_size);
}

/* ---- passes ---------------------------------------------------------------- */

enum { RP_CHUNK_CAPACITY = 128 };
struct rp_chunk {
   struct rp_chunk *next;
   uint32_t used, cap;
   struct mf_bo bo[];
};
_Static_assert(sizeof(struct rp_chunk) == 16 && _Alignof(struct rp_chunk) == 8 &&
               offsetof(struct rp_chunk, next) == 0 && offsetof(struct rp_chunk, used) == 8 &&
               offsetof(struct rp_chunk, cap) == 12 && offsetof(struct rp_chunk, bo) == 16,
               "Rust client buffer chunk");

/* A desktop pass with more draws than this renders the whole bounding box of its draws. */
#define RP_BOUND_DRAWS 64
struct mfrp_pass {
   struct mfrp_output output;
   bool writes_memory;             /* a draw used a pipeline that stores to buffers or textures */
   struct mfrp_ticket *ticket;
   struct mf_submit_cl submitted;
   uint64_t receipt;               /* 0 while a shared pass waits in the compositor's job */
   const void *share;              /* the compositor's surface it can join, until the pass ends */
   bool shared;                    /* it has joined */
   bool post_sync;
   struct mf_job job;
   struct mf_job_pool *pool;
   struct mf_bo *arena[64];        /* upload BOs: parameter blocks, setBytes data */
   uint32_t narena, arena_used;
   struct rp_chunk *wraps;         /* struct mf_bo wrappers of client BOs (the job points at them) */
   uint32_t width, height;
   bool has_depth, has_stencil;
   struct mf_bo *zero_bo;          /* zeroed memory for declared-but-unbound buffers */
   uint32_t zero_off;
   /* textures the TMU samples: UIF copies made by the TFU right before the job runs */
   struct rp_shadow {
      uint32_t handle, offset, pitch, width, height, mtl;
      struct mf_surface src, dst;
      /* a mipmapped texture: its raster levels (src) go into the mip chain 'mt' (dst level 0) */
      uint32_t levels;
      uint32_t level_offset[MFCS_MAX_LEVELS], level_pitch[MFCS_MAX_LEVELS];
      struct mf_miptree mt;
      struct shadow_cache_ent *cache_ent;
      bool needs_copy;
      uint64_t receipts[MFCS_MAX_LEVELS]; /* queued copies, one per level, checked once the pass has run */
   } shadow[RP_MAX_SHADOWS];
   uint32_t nshadow;
   uint32_t nshadow_copied;        /* shadows the TFU has filled (before an earlier job) */
   bool failed;
   /* A pass whose draws do not fit one V3D job (MF_MAX_JOB_BOS buffers, control
    * list space) runs as several jobs in order: each one after the first loads
    * the previous job's attachments. Transient aspects need scratch only on split. */
   struct mf_rt_target rts[MFRP_MAX_RTS];
   uint32_t nrt;
   uint32_t samples;               /* 1, or 4: 4x tile buffer (mf_job.msaa), attachments in V3D's sample layout */
   uint32_t layers;                /* layered pass: 1, or renderTargetArrayLength */
   struct mf_surface resolve_surf[MFRP_MAX_RTS];   /* resolve textures (bo NULL: none) */
   bool zs_on;
   enum mf_format zs_fmt;
   float zs_clear_depth;
   uint8_t zs_clear_stencil;
   struct mf_zs_target zs[2];   /* depth and stencil, independently loaded and stored */
   struct mf_bo *zs_scratch[2];
   uint8_t *vis_results;
   size_t vis_size;
   bool vis_add;                   /* add to what the buffer holds */
   uint8_t *vis_mode;              /* of each result: 0 not used, 1 boolean, 2 counting */
   struct mf_bo *vis_bo[RP_MAX_COUNTERS / RP_BO_COUNTERS];   /* the GPU's counters */
   uint32_t njobs, draws_done;
   uint32_t barriers;              /* jobs ended by mfrp_pass_barrier */
   void (*prepare_split)(void *);
   void *prepare_ctx;
   /* These refer to pass-owned arena uploads or client BO wrappers, never
    * caller setBytes pointers. The mirrors themselves are resolved at submit. */
   struct rp_qc_bounds {
      const struct mf_bo *vertex, *matrix, *index;
      uint32_t voff, moff, ioff, n, index_bytes, vertex_bytes;
      struct mf_rect clip;
      bool strip;
   } qc[RP_BOUND_DRAWS];
   uint64_t gpu_us;
};
_Static_assert(sizeof(struct rp_qc_bounds) == 72 && _Alignof(struct rp_qc_bounds) == 8 &&
               offsetof(struct rp_qc_bounds, vertex) == 0 && offsetof(struct rp_qc_bounds, matrix) == 8 &&
               offsetof(struct rp_qc_bounds, index) == 16 && offsetof(struct rp_qc_bounds, voff) == 24 &&
               offsetof(struct rp_qc_bounds, moff) == 28 && offsetof(struct rp_qc_bounds, ioff) == 32 &&
               offsetof(struct rp_qc_bounds, n) == 36 && offsetof(struct rp_qc_bounds, index_bytes) == 40 &&
               offsetof(struct rp_qc_bounds, vertex_bytes) == 44 && offsetof(struct rp_qc_bounds, clip) == 48 &&
               offsetof(struct rp_qc_bounds, strip) == 64, "Rust WindowServer draw records");

_Static_assert(sizeof(struct cs_shadow_ref) == 56 && _Alignof(struct cs_shadow_ref) == 8 &&
               offsetof(struct cs_shadow_ref, cache_ent) == 0 && offsetof(struct cs_shadow_ref, uncached_bo) == 8 &&
               offsetof(struct cs_shadow_ref, dst) == 16, "Rust compute shadow output");
_Static_assert(sizeof(struct rp_shadow) == 736 && _Alignof(struct rp_shadow) == 8 &&
               offsetof(struct rp_shadow, handle) == 0 && offsetof(struct rp_shadow, offset) == 4 &&
               offsetof(struct rp_shadow, pitch) == 8 && offsetof(struct rp_shadow, width) == 12 &&
               offsetof(struct rp_shadow, height) == 16 && offsetof(struct rp_shadow, mtl) == 20 &&
               offsetof(struct rp_shadow, src) == 24 && offsetof(struct rp_shadow, dst) == 64 &&
               offsetof(struct rp_shadow, levels) == 104 && offsetof(struct rp_shadow, level_offset) == 108 &&
               offsetof(struct rp_shadow, level_pitch) == 168 && offsetof(struct rp_shadow, mt) == 228 &&
               offsetof(struct rp_shadow, cache_ent) == 600 && offsetof(struct rp_shadow, needs_copy) == 608 &&
               offsetof(struct rp_shadow, receipts) == 616 && RP_MAX_SHADOWS == 32 && MFCS_MAX_LEVELS == 15,
               "Rust render shadow output");

/* job pools (control lists, tile state) reused across passes */
#define RP_APP_POOLS 4   /* an application's pools can hold the large lists */
/* A pass has a pool from mfrp_pass_begin until it retires. An application that encodes on several threads can have
 * many passes open, so only its submitted passes stay below RP_APP_POOLS. One pool is left for building the next pass.
 * Submitted passes retain their job, tile memory, uploads, pinned images and BO wrappers. */
static struct mfrp_pass *in_flight[RP_MAX_POOLS - 1];
static _Atomic unsigned in_flight_count;
static struct mf_job_pool *g_rp_pools[RP_MAX_POOLS];
static bool g_rp_pool_busy[RP_MAX_POOLS];

static bool
rp_window_server(void)
{
   static int known = -1;
   if (known < 0) {
      const char *prog = getprogname();
      known = prog && !strcmp(prog, "WindowServer");
   }
   return known;
}

_Static_assert(RP_MAX_POOLS == 16 && RP_APP_POOLS == 4, "Rust render pool limits");

static struct pectin_pool_snapshot
rp_pool_snapshot(void)
{
   const bool server = rp_window_server();
   return (struct pectin_pool_snapshot){&g_rp_pools, &g_rp_pool_busy, &g_dev, calloc, server};
}

/* Reusable BO pool for mfrp transient buffers (mfrp_tex shadows, mfrp_upload arenas, mfrp_zs)
 * to eliminate per-pass kernel BO alloc / zero-fill / dc civac / V3D MMU map+unmap churn.
 * Always called with g_lock held. */
static struct mf_bo *g_rp_bo_pool[RP_BO_POOL_MAX];
static uint32_t g_rp_bo_pool_n;

/* ------------------------------------------------------------------------ *
 * Persistent LRU UIF shadow cache (shared by mfrp and CSD TMU).
 *
 * Keyed by (handle, offset, width, height, pitch, format, levels, gen) where
 * gen != 0 is a monotonic texture-content generation counter maintained by
 * the caller (bumped on every CPU or GPU write, IOSurfaceGetSeed change, or
 * BO free). Unmapped GPU-only BOs (need_map=false, no_sync=true) are reused
 * across passes and frames with 0 TFU copies and 0 dc civac on cache hit.
 * Always called with g_lock held.
 * ------------------------------------------------------------------------ */
_Static_assert(MFCS_MAX_LEVELS == PECTIN_SHADOW_LEVELS && MF_MAX_LEVELS == PECTIN_SHADOW_LEVELS,
               "shadow cache mip levels");

struct shadow_cache_ent {
   struct pectin_shadow_key key;
   uint64_t lru_tick;
   uint32_t surface_id, dirty_levels, pins;
   bool valid, evicted;
   struct mf_miptree mt;
   struct mf_surface dst;
};

/* The locked Rust cache owns the tiled destination and its metadata. */
_Static_assert(sizeof(struct shadow_cache_ent) == 584 && _Alignof(struct shadow_cache_ent) == 8 &&
               offsetof(struct shadow_cache_ent, key) == 0 && offsetof(struct shadow_cache_ent, lru_tick) == 152 &&
               offsetof(struct shadow_cache_ent, surface_id) == 160 && offsetof(struct shadow_cache_ent, dirty_levels) == 164 &&
               offsetof(struct shadow_cache_ent, pins) == 168 && offsetof(struct shadow_cache_ent, valid) == 172 &&
               offsetof(struct shadow_cache_ent, evicted) == 173 && offsetof(struct shadow_cache_ent, mt.levels) == 176 &&
               offsetof(struct shadow_cache_ent, mt.size) == 180 && offsetof(struct shadow_cache_ent, mt.slice) == 184 &&
               offsetof(struct shadow_cache_ent, mt.slice[0].width) == 188 &&
               offsetof(struct shadow_cache_ent, mt.slice[0].height) == 192 &&
               sizeof(((struct mf_miptree *)0)->slice[0]) == 24 && offsetof(struct shadow_cache_ent, dst) == 544,
               "Rust shadow cache entry");

static struct shadow_cache_ent *g_shadow_cache[RP_SHADOW_CACHE_MAX];
static uint32_t g_shadow_cache_n = 0;
static uint64_t g_shadow_cache_bytes = 0;
static uint64_t g_shadow_lru = 0;

static const struct pectin_cache_ops rp_cache_ops = {
   .entries = &g_shadow_cache, .count = &g_shadow_cache_n, .bytes = &g_shadow_cache_bytes,
   .pool = &g_rp_bo_pool, .pooled = &g_rp_bo_pool_n, .ready = &g_ok,
   .device = &g_dev, .free = free,
};

static void
shadow_cache_invalidate_locked(uint32_t handle, uint32_t sid)
{
   pectin_cache_invalidate(&rp_cache_ops, handle, sid);
}

static struct pectin_cache_mip
shadow_cache_mip(const struct mf_surface *rt, const struct mfcs_texture *root, uint64_t next_gen)
{
   return (struct pectin_cache_mip){
      .store = {
         .next_gen = next_gen, .offset = rt->offset, .stride = rt->stride,
         .width = rt->width, .height = rt->height, .layers = root ? root->layers : 0,
         .is_2d = root && root->kind == MFCS_TEX_2D, .raster = rt->tiling == MF_TILING_RASTER,
      },
      .root = root, .format = rt->format, .handle = rt->bo->handle,
   };
}

static void
shadow_tfu_report(const struct pectin_shadow_copy *copy, uint8_t failure, uint32_t level, uint32_t width, uint32_t height)
{
   switch (failure) {
   case SHADOW_SYNC_FAILED:
      snprintf(copy->error, copy->capacity, "mip chain source cache sync failed (%ux%u, format %u)",
               width, height, copy->format);
      break;
   case SHADOW_LEVEL_FAILED:
      snprintf(copy->error, copy->capacity, "mip level %u copy for sampling failed (%ux%u, format %u)",
               level, width, height, copy->format);
      break;
   case SHADOW_BASE_FAILED:
      snprintf(copy->error, copy->capacity, "texture copy for sampling failed (%ux%u, format %u)",
               width, height, copy->format);
      break;
   default: abort();
   }
}

static const struct pectin_tfu_ops shadow_tfu_ops = {
   .queue = &rp_queue, .report = shadow_tfu_report,
};

void
mfcs_invalidate_bo(uint32_t handle)
{
   if (!handle)
      return;
   pthread_mutex_lock(&g_lock);
   shadow_cache_invalidate_locked(handle, 0);
   pthread_mutex_unlock(&g_lock);
}

/* The V3D recorder also owns the counter layout and frame reporting policy.
 * Keep file descriptors, thread identities and image lookup in this adapter. */
struct perf_times {
   uint64_t wall, thread, user, system;
};
_Static_assert(sizeof(struct mfcs_perf_frame) == 168 && _Alignof(struct mfcs_perf_frame) == 8 &&
               offsetof(struct mfcs_perf_frame, csd_top_us) == 16 && offsetof(struct mfcs_perf_frame, csd_top_name) == 24 &&
               offsetof(struct mfcs_perf_frame, shadow_tfu_us) == 88 && offsetof(struct mfcs_perf_frame, mfrp_us) == 104 &&
               offsetof(struct mfcs_perf_frame, mfws_us) == 120 && offsetof(struct mfcs_perf_frame, sync_us) == 136 &&
               offsetof(struct mfcs_perf_frame, sync_skipped) == 164, "mfcs_perf_frame");
_Static_assert(sizeof(struct perf_times) == 32 && _Alignof(struct perf_times) == 8, "perf_times");

struct perf_io {
   bool (*enabled)(void);
   int (*open_log)(void);
   int (*close_log)(int);
   void (*write_log)(int, const uint8_t *, size_t);
   struct perf_times (*sample)(uint64_t, bool *);
   uintptr_t (*offset)(uintptr_t);
};
_Static_assert(sizeof(struct perf_io) == 48 && offsetof(struct perf_io, offset) == 40, "perf_io");
void pectin_perf_take(struct mfcs_perf_frame *, const struct perf_io *);

#if PECTIN_GRAPHICS_DIAGNOSTICS
/* Per-frame breakdown log for measurement runs, off unless the flag file exists: WindowServer polls
 * /private/tmp/pectin_perf_frames every 16 frames; while it exists, every frame appends one line to
 * /private/tmp/pectin_perf_frames.log (truncated when the flag appears, so each run starts empty;
 * at most 20,000 lines per run). Times in microseconds. */
#define PERF_FRAMES_FLAG "/private/tmp/pectin_perf_frames"
#define PERF_FRAMES_LOG  "/private/tmp/pectin_perf_frames.log"

static bool
perf_enabled(void)
{
   struct stat st;
   return stat(PERF_FRAMES_FLAG, &st) == 0;
}

static int
perf_open(void)
{
   int fd = open(PERF_FRAMES_LOG, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_CLOEXEC, 0644);
   if (fd >= 0) {
      Dl_info di;
      char hdr[256];
      bool found = dladdr((void *)perf_open, &di);
      int n = snprintf(hdr, sizeof(hdr), "# perf_frames pid=%d image=%s base=%p (us; k: n/us(gpu us))\n",
                       (int)getpid(), found && di.dli_fname ? di.dli_fname : "?", found ? di.dli_fbase : NULL);
      if (n > 0 && (size_t)n < sizeof(hdr))
         (void)write(fd, hdr, (size_t)n);
   }
   return fd;
}

static void
perf_write(int fd, const uint8_t *bytes, size_t len)
{
   (void)write(fd, bytes, len);
}

static struct perf_times
perf_sample(uint64_t wall, bool *compare_thread)
{
   /* The Rust report lock serializes this identity with the corresponding times. */
   static pthread_t previous;
   uint64_t thread = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) / 1000u;
   struct rusage ru;
   getrusage(RUSAGE_SELF, &ru);
   uint64_t user = (uint64_t)ru.ru_utime.tv_sec * 1000000u + (uint64_t)ru.ru_utime.tv_usec;
   uint64_t system = (uint64_t)ru.ru_stime.tv_sec * 1000000u + (uint64_t)ru.ru_stime.tv_usec;
   *compare_thread = *compare_thread && pthread_equal(previous, pthread_self());
   previous = pthread_self();
   return (struct perf_times){wall, thread, user, system};
}

static uintptr_t
perf_caller_offset(uintptr_t address)
{
   Dl_info di;
   return dladdr((void *)address, &di) && di.dli_fbase ? address - (uintptr_t)di.dli_fbase : address;
}

#endif

void
mfcs_perf_take(struct mfcs_perf_frame *out)
{
#if PECTIN_GRAPHICS_DIAGNOSTICS
   static const struct perf_io io = {perf_enabled, perf_open, close, perf_write, perf_sample, perf_caller_offset};
   pectin_perf_take(out, &io);
#else
   pectin_perf_take(out, NULL);
#endif
}

static struct rp_chunk *
rp_alloc_chunk(void)
{
   struct rp_chunk *chunk = calloc(1, sizeof(*chunk) + RP_CHUNK_CAPACITY * sizeof(struct mf_bo));
   if (chunk)
      chunk->cap = RP_CHUNK_CAPACITY;
   return chunk;
}

static struct pectin_wrappers
rp_wrappers(struct mfrp_pass *ps)
{
   return (struct pectin_wrappers){&ps->wraps, rp_alloc_chunk};
}

static struct pectin_pass_buffers
rp_release_start(void *data)
{
   struct mfrp_pass *ps = data;
   _Static_assert(ARRAY_SIZE(ps->vis_bo) == 32 && RP_MAX_POOLS == 16, "Rust pass release tables");
   return (struct pectin_pass_buffers){
      .scratch = {ps->zs_scratch[0], ps->zs_scratch[1]}, .arena = ps->arena, .count = ps->narena,
      .job = &ps->job, .visibility = ps->vis_bo, .modes = ps->vis_mode, .pool = ps->pool, .wrappers = ps->wraps,
   };
}

static uint32_t
rp_shadow_count(void *data)
{
   const struct mfrp_pass *ps = data;
   return ps->nshadow;
}

static struct pectin_shadow_hold
rp_shadow_hold(void *data, uint32_t index)
{
   struct mfrp_pass *ps = data;
   struct rp_shadow *shadow = &ps->shadow[index];
   return (struct pectin_shadow_hold){&shadow->cache_ent, &shadow->dst.bo};
}

static void
rp_reset_shadows(void *data)
{
   struct mfrp_pass *ps = data;
   ps->nshadow = ps->nshadow_copied = 0;
}

static const struct pectin_pass_storage rp_storage_ops = {
   .cache = &rp_cache_ops, .start = rp_release_start, .count = rp_shadow_count, .shadow = rp_shadow_hold,
   .reset = rp_reset_shadows, .pools = g_rp_pools, .busy = g_rp_pool_busy,
};

static void
rp_pass_free_locked(struct mfrp_pass *ps)
{
   pectin_release_pass(&rp_storage_ops, ps);
}

static struct pectin_pass_job
rp_job_shape(const struct mfrp_pass *ps)
{
   return (struct pectin_pass_job){ps->nrt, ps->samples, ps->layers, ps->njobs, ps->zs_on};
}

/* Damage brackets the actual GPU write, including a queued job's lifetime.
 * A failed store invalidates the region even if a different thread has
 * already consumed the first mark. */

static struct pectin_damage
rp_damage(void *data)
{
   const struct mfrp_pass *ps = data;
   return (struct pectin_damage){
      .job = rp_job_shape(ps), .failed = ps->failed, .width = ps->width, .height = ps->height,
      .output = &ps->output, .bounds = &ps->job.store_bounds, .target = &ps->job.rt[0],
   };
}

static uint32_t
rp_copied(void *data)
{
   const struct mfrp_pass *ps = data;
   return ps->nshadow_copied;
}

static struct pectin_pending_copy
rp_pending_copy(void *data, uint32_t index)
{
   struct mfrp_pass *ps = data;
   struct rp_shadow *sh = &ps->shadow[index];
   return (struct pectin_pending_copy){sh->receipts, sh->levels, sh->handle};
}

void
mfrp_pass_share(struct mfrp_pass *ps, const void *surface)
{
   ps->share = surface;
}

/* Keep the atomic accesses next to their native owners. The compositor
 * can publish a shared receipt while another thread holds g_lock. */
static uint64_t
rp_retire_step(void *context, uint8_t step, uint64_t value)
{
   _Static_assert(MF_PART_FAILED == UINT64_MAX && PECTIN_FAULT_NONE == 0 && PECTIN_FAULT_OTHER == 4,
                  "Rust render retirement status");
   struct mfrp_pass *ps = context;
   switch (step) {
   case RP_RETIRE_CLEAR_FAULT:
      __atomic_store_n(&g_kio_used->last_fault, PECTIN_FAULT_NONE, __ATOMIC_RELAXED);
      break;
   case RP_RETIRE_RECEIPT: return __atomic_load_n(&ps->receipt, __ATOMIC_ACQUIRE);
   case RP_RETIRE_READ_FAULT: return __atomic_load_n(&g_kio_used->last_fault, __ATOMIC_RELAXED);
   case RP_RETIRE_FAIL: {
      uint32_t none = PECTIN_FAULT_NONE;
      __atomic_compare_exchange_n(&ps->ticket->fault, &none, (uint32_t)value, false,
                                  __ATOMIC_RELAXED, __ATOMIC_RELAXED);
      __atomic_store_n(&ps->ticket->failed, 1, __ATOMIC_RELEASE);
      break;
   }
   case RP_RETIRE_DEQUEUE:
      --in_flight_count;
      memmove(in_flight, in_flight + 1, in_flight_count * sizeof(in_flight[0]));
      __atomic_sub_fetch(&g_kio_used->render_pending, 1u, __ATOMIC_RELAXED);
      __atomic_sub_fetch(&ps->ticket->outstanding, 1u, __ATOMIC_RELEASE);
      break;
   default: abort();
   }
   return 0;
}

static void
rp_drain_locked(void)
{
   pectin_pending_drain(&rp_pending_ops, NULL);
}

void
mfrp_desktop_barrier(void)
{
   if (!in_flight_count) return;
   pthread_mutex_lock(&g_lock);
   rp_drain_locked();
   pthread_mutex_unlock(&g_lock);
}

static uint32_t
rp_pending_output(uint32_t index)
{
   return in_flight[index]->output.sid;
}

static struct pectin_chunk
rp_next_chunk(void *data, const void *previous, bool waits)
{
   const struct mfrp_pass *ps = data;
   const struct rp_chunk *last = previous;
   const struct rp_chunk *c = last ? last->next : ps->wraps;
   _Static_assert(RP_CHUNK_CAPACITY == 128, "Rust binding snapshot capacity");
   if (!c || (waits && !g_kio_used))
      return (struct pectin_chunk){0};
   return (struct pectin_chunk){c, c->bo, c->used};
}

static uint32_t
rp_pending_count(void)
{
   return in_flight_count;
}

static void *
rp_pending_at(uint32_t index)
{
   return in_flight[index];
}

static struct pectin_cache_targets
rp_cache_targets(void *pass)
{
   const struct mfrp_pass *ps = pass;
   return (struct pectin_cache_targets){&ps->rts, ps->nrt, ps->output.sid};
}

static bool
rp_outstanding(const void *data)
{
   const struct mfrp_ticket *ticket = data;
   return __atomic_load_n(&ticket->outstanding, __ATOMIC_RELAXED) != 0;
}

static struct pectin_submission
rp_submission(void *data)
{
   const struct mfrp_pass *ps = data;
   return (struct pectin_submission){&ps->submitted, ps->post_sync};
}

static const struct pectin_pending_ops rp_pending_ops = {
   .count = rp_pending_count, .server = rp_window_server, .at = rp_pending_at, .output = rp_pending_output,
   .chunk = rp_next_chunk, .perform = rp_retire_step, .storage = &rp_storage_ops,
   .copied = rp_copied, .transfer = rp_pending_copy, .queue = &rp_queue, .targets = rp_cache_targets,
   .submission = rp_submission,
   .damage = rp_damage, .outstanding = rp_outstanding,
};

static void
rp_wait_storage_locked(struct pectin_access access)
{
   pectin_pending_wait(&rp_pending_ops, access);
}

static void
rp_wait_access_locked(uint32_t handle, uint32_t va, bool shared_read)
{
   rp_wait_storage_locked((struct pectin_access){handle, va, 0, shared_read});
}

static void
rp_wait_handle_locked(uint32_t handle)
{
   rp_wait_access_locked(handle, 0, false);
}

void
mfrp_wait_resource(uint32_t handle)
{
   if (!handle || !in_flight_count) return;
   pthread_mutex_lock(&g_lock);
   rp_wait_handle_locked(handle);
   pthread_mutex_unlock(&g_lock);
}

int
mfrp_resource_idle(uint32_t handle)
{
   if (!handle || !in_flight_count) return true;
   pthread_mutex_lock(&g_lock);
   const bool idle = pectin_pending_idle(&rp_pending_ops, handle);
   pthread_mutex_unlock(&g_lock);
   return idle;
}

void
mfrp_wait_surface(uint32_t handle, uint32_t sid)
{
   if (!in_flight_count) return;
   pthread_mutex_lock(&g_lock);
   rp_wait_storage_locked((struct pectin_access){.handle = handle, .surface_id = sid});
   pthread_mutex_unlock(&g_lock);
}

void
mfrp_wait_writes(uint32_t handle, uint32_t va)
{
   if (!handle || !in_flight_count) return;
   pthread_mutex_lock(&g_lock);
   rp_wait_access_locked(handle, va, true);
   pthread_mutex_unlock(&g_lock);
}

void
mfrp_enqueue(struct mfrp_pass *pass, struct mfrp_ticket *ticket)
{
   pass->ticket = ticket;
}

_Static_assert(PECTIN_FAULT_TIMEOUT == 1 && PECTIN_FAULT_PAGE == 2 && PECTIN_FAULT_MEMORY == 3,
               "Rust mfrp_metal_error fault values");

int
mfrp_finish(struct mfrp_ticket *ticket)
{
   if (__atomic_load_n(&ticket->outstanding, __ATOMIC_ACQUIRE)) {
      pthread_mutex_lock(&g_lock);
      pectin_pending_drain(&rp_pending_ops, ticket);
      pthread_mutex_unlock(&g_lock);
   }
   return !__atomic_load_n(&ticket->failed, __ATOMIC_ACQUIRE);
}

void
mfrp_s8_move(void *image, uint32_t width, uint32_t height, uint32_t x, uint32_t y, uint32_t w, uint32_t h,
             void *rows, uint32_t pitch, int load)
{
   const struct pectin_stencil_layout s = pectin_stencil_layout(width, height);
   const enum v3d_tiling_mode tiling = s.use_xor ? V3D_TILING_UIF_XOR : V3D_TILING_UIF_NO_XOR;
   const uint32_t padded = s.padded;
   const struct pipe_box box = { .x = x, .y = y, .width = w, .height = h, .depth = 1 };
   if (load)
      v3d_load_tiled_image(rows, pitch, image, s.stride, tiling, 1, padded, &box);
   else
      v3d_store_tiled_image(image, s.stride, rows, pitch, tiling, 1, padded, &box);
}

static struct pectin_job_targets
rp_job_targets(void *data)
{
   struct mfrp_pass *ps = data;
   return (struct pectin_job_targets){
      .device = &g_dev, .job = &ps->job, .pool = &ps->pool, .colors = &ps->rts, .aspects = &ps->zs,
      .count = &ps->nrt, .jobs = &ps->njobs, .depth = &ps->zs_clear_depth, .stencil = &ps->zs_clear_stencil,
      .width = ps->width, .height = ps->height, .samples = ps->samples, .layers = ps->layers,
      .format = ps->zs_fmt, .zs = ps->zs_on,
   };
}

struct rp_completion {
   struct mfrp_pass *pass;
   enum mf_rp_end reason;
   char *err;
   size_t err_size;
   struct mf_submit_cl commands;
   uint32_t draws, bos;
   const struct mfcs_texture *root;
   uint64_t next_gen, *gpu_us;
};

static const struct pectin_completion_ops rp_completion_ops;

static struct pectin_copy_slot
rp_copy_slot(void *data, uint32_t index)
{
   struct rp_completion *job = data;
   struct rp_shadow *sh = &job->pass->shadow[index];
   struct pectin_copy_slot slot = {.needs_copy = &sh->needs_copy, .entry = sh->cache_ent};
   /* A clean cache hit has no raster source. */
   if (sh->needs_copy)
      slot.state = (struct pectin_copy_state){
         .destination = sh->dst.bo->handle, .pending = in_flight_count, .levels = sh->levels,
         .ticket = job->pass->ticket != NULL, .queued_compute = g_kio_used && g_kio_used->queued_compute,
         .destination_clean = sh->dst.bo->no_sync, .source_clean = sh->src.bo->no_sync,
      };
   return slot;
}

static struct pectin_copy_reader
rp_copy_reader(uint32_t index)
{
   struct mfrp_pass *prior = in_flight[index];
   return (struct pectin_copy_reader){prior, __atomic_load_n(&prior->receipt, __ATOMIC_ACQUIRE), &prior->nshadow};
}

static uint32_t
rp_reader_destination(void *reader, uint32_t slot)
{
   const struct mfrp_pass *prior = reader;
   return prior->shadow[slot].dst.bo->handle;
}

static struct pectin_access
rp_copy_access(void *data, uint32_t index)
{
   const struct rp_completion *job = data;
   const struct rp_shadow *sh = &job->pass->shadow[index];
   return (struct pectin_access){sh->handle, sh->src.bo->offset, sh->src.bo->surface_id, sh->src.bo->shared_read};
}

static struct pectin_shadow_copy
rp_copy_inputs(void *data, uint32_t index, bool queued, struct mf_surface *source)
{
   const struct rp_completion *job = data;
   struct rp_shadow *sh = &job->pass->shadow[index];
   *source = sh->src;
   return (struct pectin_shadow_copy){
      .destination = &sh->dst, .tree = &sh->mt, .offsets = sh->level_offset, .pitches = sh->level_pitch,
      .receipts = queued ? sh->receipts : NULL, .error = job->err, .capacity = job->err_size,
      .width = sh->width, .height = sh->height, .format = sh->mtl, .levels = sh->levels,
   };
}

static struct pectin_copy_cursor
rp_copy_cursor(void *data)
{
   const struct rp_completion *job = data;
   return (struct pectin_copy_cursor){&job->pass->nshadow_copied, job->pass->nshadow};
}

static const struct pectin_copy_ops rp_copy_ops = {
   .slot = rp_copy_slot, .reader = rp_copy_reader, .destination = rp_reader_destination,
   .access = rp_copy_access, .copy = rp_copy_inputs, .tfu = &shadow_tfu_ops,
};

void
mfrp_track_output(struct mfrp_pass *ps, struct mfrp_output output)
{
   pectin_track_output(&ps->output, output, ps->nrt, &ps->rts[0].surf.bo);
}

static struct pectin_share
rp_share_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_share){
      .surface = ps->share, .writes_memory = ps->writes_memory, .failed = ps->failed,
   };
}

static struct pectin_queue
rp_queue_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_queue){
      .job = rp_job_shape(ps), .ticket = ps->ticket != NULL, .queued_compute = g_kio_used && g_kio_used->queued_compute,
      .output = &ps->output, .target = ps->job.rt[0].surf.bo,
   };
}

static struct pectin_recording
rp_recording(void *data)
{
   struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   _Static_assert(MF_RP_FINAL == 0, "Rust final pass reason");
   return (struct pectin_recording){
      .pass = ps, .job = &ps->job, .commands = &job->commands, .gpu_us = &ps->gpu_us, .output = job->gpu_us,
      .draws_done = &ps->draws_done, .receipt = &ps->receipt, .shared = &ps->shared,
      .draws = &job->draws, .reason = job->reason, .post = &ps->post_sync,
      .buffers = &job->bos, .job_buffers = &ps->job.bo_count,
      .width = ps->width, .height = ps->height, .target = &ps->rts[0].surf.bo,
   };
}

static void
rp_in_flight(struct mfrp_pass *ps)
{
   __atomic_add_fetch(&ps->ticket->outstanding, 1u, __ATOMIC_RELEASE);
   in_flight[in_flight_count] = ps;
   ++in_flight_count;
   __atomic_add_fetch(&g_kio_used->render_pending, 1u, __ATOMIC_RELAXED);
}

#if PECTIN_GRAPHICS_DIAGNOSTICS
static void
rp_fail_ticket(void *data)
{
   const struct rp_completion *job = data;
   __atomic_store_n(&job->pass->ticket->failed, 1, __ATOMIC_RELEASE);
}

#endif

static void
rp_publish_submission(void *data)
{
   const struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   ps->submitted = job->commands;
   rp_in_flight(ps);
#if PECTIN_GRAPHICS_DIAGNOSTICS
   if (g_log) logf_("mfrp: submitted with %u pending renders", (unsigned)in_flight_count);
#endif
}

void
mfrp_pass_set_prepare_split(struct mfrp_pass *ps, void (*prepare)(void *), void *ctx)
{
   ps->prepare_split = prepare;
   ps->prepare_ctx = ctx;
}

static struct pectin_preserve
rp_preserve(void *data)
{
   const struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   struct pectin_preserve state = {.colors = ps->job.rt, .count = ps->job.nrt};
   if (ps->zs_on) {
      state.next = ps->zs;
      state.scratch = &ps->zs_scratch;
      state.plan = (struct pectin_pass){
         .width = ps->width, .height = ps->height, .samples = ps->samples, .layers = ps->layers,
         .zs_format = ps->zs_fmt, .has_depth = ps->has_depth, .has_stencil = ps->has_stencil, .zs_on = true,
      };
   }
   return state;
}

struct rp_begin {
   const struct mfrp_pass_desc *desc;
   struct mfrp_pass *pass;
   struct mf_rt_target targets[MFRP_MAX_RTS];
};

/* A non-null pass means that mfrp_pass_begin owns g_lock until it
 * commits the job or frees every allocation made by the callbacks. */
static bool
rp_begin_allocate(void *data, const struct pectin_pass *plan, struct pectin_begin_view *view)
{
   struct rp_begin *begin = data;
   struct mfrp_pass *ps = calloc(1, sizeof(*ps));
   if (!ps)
      return false;
   begin->pass = ps;
   ps->samples = plan->samples;
   ps->layers = plan->layers;
   ps->has_depth = plan->has_depth;
   ps->has_stencil = plan->has_stencil;
   ps->zs_on = plan->zs_on;
   if (ps->zs_on)
      ps->zs_fmt = plan->zs_format;
   pthread_mutex_lock(&g_lock);
   *view = (struct pectin_begin_view){rp_wrappers(ps), begin->targets, ps->resolve_surf, ps->zs, ps};
   return true;
}

static struct pectin_pool_snapshot
rp_begin_snapshot(void *data)
{
   const struct rp_begin *begin = data;
   begin->pass->width = begin->desc->width;
   begin->pass->height = begin->desc->height;
   return rp_pool_snapshot();
}

struct mfrp_pass *
mfrp_pass_begin(const struct mfrp_pass_desc *d, char *err, size_t err_size)
{
   err[0] = 0;
   if (!g_ok) {
      snprintf(err, err_size, "GPU back end not initialised");
      return NULL;
   }
   struct rp_begin begin = {.desc = d};
   static const struct pectin_begin_ops ops = {
      .allocate = rp_begin_allocate, .pending = &rp_pending_ops, .snapshot = rp_begin_snapshot,
      .targets = rp_job_targets,
   };
   const struct pectin_pass_diagnostic error = pectin_begin_pass(d, &begin, &ops);
   if (error.text[0])
      snprintf(err, err_size, "%s", error.text);
   if (!begin.pass)
      return NULL;
   if (error.text[0]) {
      rp_pass_free_locked(begin.pass);
      pthread_mutex_unlock(&g_lock);
      logf_("mfrp: pass refused: %s", err);
      return NULL;
   }
   pthread_mutex_unlock(&g_lock);
   return begin.pass;
}

int
mfrp_pipeline_writes_memory(const struct mfrp_pipeline *p)
{
   const bool vertex = __atomic_load_n(&p->vs.read_only, __ATOMIC_RELAXED);
   const bool fragment = __atomic_load_n(&p->fs.read_only, __ATOMIC_RELAXED);
   return pectin_render_writes_memory(vertex, fragment);
}

int
mfrp_pass_writes_memory(const struct mfrp_pass *ps)
{
   return ps->writes_memory;
}

void
mfrp_pass_abort(struct mfrp_pass *ps)
{
   if (!ps)
      return;
   pthread_mutex_lock(&g_lock);
   rp_pass_free_locked(ps);
   pthread_mutex_unlock(&g_lock);
}

static struct pectin_wrappers
shadow_wrappers(void *data)
{
   const struct shadow_request *job = data;
   return rp_wrappers(job->pass);
}

static struct pectin_shadow_output
shadow_output(void *data)
{
   const struct shadow_request *job = data;
   struct mfrp_pass *ps = job->pass;
   return (struct pectin_shadow_output){
      .compute = job->compute, .render = ps ? ps->shadow : NULL, .count = ps ? &ps->nshadow : NULL,
      .error = job->err, .capacity = job->err_size,
   };
}

static const struct pectin_shadow_ops shadow_ops = {
   .wrappers = shadow_wrappers, .cache = &rp_cache_ops, .tfu = &shadow_tfu_ops,
   .calloc = calloc, .clock = &g_shadow_lru, .output = shadow_output,
};

static uint32_t g_last_vb_stride;
uint32_t
mfrp_debug_last_vb_stride(void)
{
   return g_last_vb_stride;
}

/* The binding retains the native surface and all unrelated state. */
static void
rp_sampler_state(struct mf_texture_binding *tb, struct pectin_sampler_state state)
{
   tb->sampler_explicit = true;
   tb->min_linear = state.min_linear;
   tb->mag_linear = state.mag_linear;
   tb->wrap_s = state.wrap_s;
   tb->wrap_t = state.wrap_t;
   tb->border = state.border;
   tb->mip_filter = state.mip_filter;
   tb->min_lod = state.min_lod;
   tb->max_lod = state.max_lod;
   tb->max_aniso = state.max_aniso;
   tb->swizzle_explicit = true;
   memcpy(tb->swizzle, state.swizzle, 4);
}

void
mfrp_pass_set_visibility(struct mfrp_pass *ps, void *results, size_t size, int add)
{
   ps->vis_results = results;
   ps->vis_size = size;
   ps->vis_add = add;
}

static struct pectin_counter_storage
rp_counters(struct mfrp_pass *ps, char *err, size_t err_size)
{
   return (struct pectin_counter_storage){
      .device = &g_dev, .modes = &ps->vis_mode, .buffers = &ps->vis_bo,
      .calloc = calloc, .error = err, .error_size = err_size, .enabled = ps->vis_results != NULL,
   };
}

int
mfrp_pass_count_at(struct mfrp_pass *ps, uint32_t offset, int boolean, char *err, size_t err_size)
{
   pthread_mutex_lock(&g_lock);
   const struct pectin_counter_storage storage = rp_counters(ps, err, err_size);
   const bool ok = pectin_select_counter(&storage, offset, ps->vis_size, boolean);
   pthread_mutex_unlock(&g_lock);
   return ok;
}

static struct pectin_visibility
rp_visibility(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   _Static_assert(RP_MAX_COUNTERS == 32768 && RP_BO_COUNTERS == 1024 && RP_COUNTER_BYTES == 65536,
                  "Rust visibility block layout");
   return (struct pectin_visibility){ps->vis_mode, ps->vis_bo, ps->vis_results, ps->vis_add};
}

/* One invocation of mfrp_draw. Each stencil subdraw gets a fresh key,
 * upload table and V3D record. No native pointer escapes through Rust. */
struct rp_draw_context {
   struct rp_compile_job work;
   struct rp_completion split;
   struct mfrp_pass *ps;
   const struct mfrp_draw_state *st;
   struct mfrp_draw_state *stencil;
   const struct mfrp_draw *dr;
   char *err;
   size_t err_size;
   struct pectin_primitive prim;
   struct rp_key key;
   struct sampler_key samplers[RP_NUM_SMP];
   struct rp_variant *v;
   struct mf_bo **ubos, **used;
   uint32_t *offs;
   struct mf_bo *upload;
   uint32_t upload_offset;
   struct mf_draw draw;
   uint32_t referenced_buffers;
   struct mf_draw_rt rts[MF_MAX_RTS];
};

static void *
rp_draw_split(void *data, bool resources, bool *prepare)
{
   struct rp_draw_context *ctx = data;
   ctx->split = (struct rp_completion){
      .pass = ctx->ps, .reason = resources ? MF_RP_RESOURCE : MF_RP_LIST, .err = ctx->err, .err_size = ctx->err_size,
   };
   *prepare = ctx->ps->prepare_split != NULL;
   return &ctx->split;
}

static void
rp_draw_stencil(void *data, struct pectin_stencil_step s)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_draw_state *step = ctx->stencil;
   step->stencil_step = s.number;
   step->stencil_ref_front = step->stencil_ref_back = s.reference;
   step->depth_write = s.depth_write;
   step->stencil_front.write_mask = s.front;
   step->stencil_back.write_mask = s.back;
}

static struct pectin_variant_draw
rp_draw_selection(void *data)
{
   struct rp_draw_context *ctx = data;
   const struct mfrp_draw_state *st = ctx->st;
   return (struct pectin_variant_draw){
      .pipeline = st->pipeline, .state = st, .key = &ctx->key, .original = ctx->samplers,
      .selected = &ctx->v, .primitive = &ctx->prim, .error = ctx->err, .size = ctx->err_size, .job = &ctx->work,
      .metal = ctx->dr->primitive, .fill = st->fill_mode, .flip = st->flip_point_coord, .restart = st->restart,
   };
}

static struct pectin_draw_inputs
rp_draw_inputs(void *data, bool tracing)
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pipeline *p = ctx->st->pipeline;
   const struct mfrp_pass *ps = ctx->ps;
   _Static_assert(MFCS_MAX_TEXTURES == 16 && RP_PARAM_BYTES == 528 && RP_MIP_TABLE == 768 && RP_MIP_SLOT_BYTES == 256,
                  "Rust render parameter layout");
   _Static_assert(MFCS_PARAM_UBO == 31 && RP_UBO_VS_TEX == 32 && RP_UBO_FS_TEX == 80 && RP_NUM_UBOS == 96 &&
                  RP_ZERO_BYTES == (16u << 10), "Rust stage UBO layout");
   return (struct pectin_draw_inputs){
      .state = ctx->st, .draw = ctx->dr, .colors = p->color, .formats = p->rt_fmt,
      .stride = &ctx->draw.vb.stride, .ubos = &ctx->ubos, .zero = &ps->zero_bo,
      .indices = p->attr_buf, .layouts = p->layout, .visibility_size = ps->vis_size,
      .width = ps->width, .height = ps->height, .mip_used = ctx->v->mip_used,
      .raster = tracing ? ctx->key.raster_fragment_mask : 0, .targets = p->nrt, .attributes = p->nattrs,
      .vertex_buffers = p->vs.info.buffer_mask, .fragment_buffers = p->fs.info.buffer_mask,
      .vertex_textures = p->vs.tex_mask, .fragment_textures = p->fs.tex_mask,
      .vertex_read_only = p->vs.read_only, .fragment_read_only = p->fs.read_only,
      .tracing = tracing, .logging = g_log != NULL, .software = p->nrt && p->ms.software_blend,
      .has_zs = ps->job.has_zs, .has_depth = ps->job.has_zs && ps->has_depth,
      .has_stencil = ps->job.has_zs && ps->has_stencil,
      .units = ctx->v->units, .samplers = ctx->samplers,
      .name = p->name, .target = &ps->rts[0].surf.bo, .instructions = ctx->v->rp.fs.qpu_count,
      .first_offset = p->attr_off[0], .first_components = p->attr_comps[0], .fixed = p->qc_fixed_position,
   };
}

static bool
rp_draw_tables(void *data)
{
   struct rp_draw_context *ctx = data;
   ctx->used = NULL;
   ctx->ubos = calloc(RP_NUM_UBOS, sizeof(*ctx->ubos));
   ctx->offs = calloc(RP_NUM_UBOS, sizeof(*ctx->offs));
   return ctx->ubos && ctx->offs;
}

static struct pectin_upload_arena
rp_draw_arena(void *data)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   _Static_assert(ARRAY_SIZE(ps->arena) == 64, "Rust upload arena limit");
   return (struct pectin_upload_arena){&ps->arena, &ps->narena, &ps->arena_used, &ctx->upload, &ctx->upload_offset};
}

static void
rp_draw_attach(void *data)
{
   struct rp_draw_context *ctx = data;
   ctx->ubos[MFCS_PARAM_UBO] = ctx->upload;
   ctx->offs[MFCS_PARAM_UBO] = ctx->upload_offset;
   memset(&ctx->draw, 0, sizeof(ctx->draw));
   ctx->draw.pipeline = &ctx->v->rp;
   ctx->draw.ubos = ctx->ubos;
   ctx->draw.ubo_offsets = ctx->offs;
   ctx->draw.ubo_count = RP_NUM_UBOS;
}

static struct pectin_draw_tables
rp_draw_bindings(void *data)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   _Static_assert(RP_NUM_UBOS == 96, "draw binding table capacity");
   return (struct pectin_draw_tables){
      .buffers = ctx->ubos, .offsets = ctx->offs,
      .upload = &ctx->upload, .upload_offset = &ctx->upload_offset,
      .zero = &ps->zero_bo, .zero_offset = &ps->zero_off,
      .vertex = &ctx->draw.vb, .extra = ctx->draw.extra_vbs, .last_stride = &g_last_vb_stride,
   };
}

static void
rp_draw_raster(void *data, struct pectin_metal_raster r, struct mf_bo *index)
{
   struct rp_draw_context *ctx = data;
   struct mf_draw *d = &ctx->draw;
   const struct mfrp_draw *dr = ctx->dr;
   if (dr->indexed) {
      d->index_bo = index;
      d->index_offset = dr->index.offset;
      d->index_buffer_size = dr->index.size;
      d->primitive_restart = ctx->prim.restart;
   }
   d->cull_mode = r.cull_mode;
   d->front_ccw = r.front_ccw;
   d->provoking_first = r.provoking_first;
   d->wireframe = r.wireframe;
   d->wirepoints = r.wirepoints;
   d->index_type = r.index_type;
}

static bool
rp_draw_slots(void *data, const struct pectin_vertex_slots *result)
{
   struct rp_draw_context *ctx = data;
   const struct mfrp_pipeline *p = ctx->st->pipeline;
   struct mf_draw *d = &ctx->draw;
   _Static_assert(ARRAY_SIZE(d->extra_vbs) == 4 && ARRAY_SIZE(d->attr_vb) == MFRP_MAX_ATTRS &&
                  ARRAY_SIZE(d->attr_divisor) == MFRP_MAX_ATTRS && ARRAY_SIZE(d->attr_offsets) == MFRP_MAX_ATTRS &&
                  ARRAY_SIZE(d->attr_type) == MFRP_MAX_ATTRS, "Rust vertex slots");
   memcpy(d->attr_vb, result->slots, result->count * sizeof(*d->attr_vb));
   memcpy(d->attr_divisor, result->divisors, result->count * sizeof(*d->attr_divisor));
   memcpy(d->attr_offsets, p->attr_off, result->count * sizeof(*d->attr_offsets));
   memcpy(d->attr_type, p->attr_type, result->count * sizeof(*d->attr_type));
   if (result->status == RP_VERTEX_READY)
      return true;
   if (result->status == RP_VERTEX_FULL)
      snprintf(ctx->err, ctx->err_size, "%s: attributes from more than 5 vertex buffers", p->name);
   else if (result->status == RP_VERTEX_UNBOUND)
      snprintf(ctx->err, ctx->err_size, "%s: vertex buffer %u is not bound", p->name, result->buffer);
   else
      snprintf(ctx->err, ctx->err_size, "%s: out of upload memory", p->name);
   return false;
}

static struct mf_bo **
rp_draw_used_storage(void *data, uint32_t count)
{
   struct rp_draw_context *ctx = data;
   ctx->used = calloc(count, sizeof(*ctx->used));
   return ctx->used;
}

static uint32_t
rp_draw_targets(void *data, const struct mf_draw_rt targets[MF_MAX_RTS], const char *text)
{
   struct rp_draw_context *ctx = data;
   if (text)
      logf_("mfrp:  draw %s v%u (%u vertices, %u instances) fs textures%s", ctx->st->pipeline->name,
            ctx->v->serial, ctx->dr->vertex_count, ctx->dr->instance_count, text);
   memcpy(ctx->rts, targets, sizeof(ctx->rts));
   ctx->draw.rt = ctx->rts;
   return ctx->ps->job.nrt;
}

static void
rp_draw_viewport(void *data, const struct pectin_viewport *v, const struct pectin_depth_stencil *zs,
                 const struct pectin_stencil_faces *faces)
{
   struct rp_draw_context *ctx = data;
   const struct mfrp_draw_state *st = ctx->st;
   struct mf_draw *d = &ctx->draw;
   d->has_blend_color = st->has_blend_color;
   memcpy(d->blend_color, st->blend_color, sizeof(d->blend_color));
   d->vp_x = v->viewport[0];
   d->vp_y = v->viewport[1];
   d->vp_w = v->viewport[2];
   d->vp_h = v->viewport[3];
   d->vp_zmin = v->viewport[4];
   d->vp_zmax = v->viewport[5];
   d->has_scissor = v->has_scissor;
   d->sc_x0 = v->scissor[0];
   d->sc_y0 = v->scissor[1];
   d->sc_x1 = v->scissor[2];
   d->sc_y1 = v->scissor[3];
   if (!zs)
      return;
   d->depth_enable = zs->depth_enable;
   d->depth_write = zs->depth_write;
   d->depth_func = st->depth_compare;
   d->depth_clamp = st->depth_clamp;
   d->depth_bias_enable = zs->depth_bias_enable;
   d->depth_bias_units = st->depth_bias;
   d->depth_bias_factor = st->depth_slope;
   d->depth_bias_limit = st->depth_bias_clamp;
   d->depth_bounds_enable = zs->depth_bounds_enable;
   d->depth_bounds_min = st->depth_bounds_min;
   d->depth_bounds_max = st->depth_bounds_max;
   d->stencil_enable = zs->stencil_enable;
   if (faces) {
      d->stencil_front = faces->front;
      d->stencil_back = faces->back;
      d->stencil_two_sided = faces->two_sided;
   }
}

static struct pectin_counter_storage
rp_draw_counter(void *data)
{
   struct rp_draw_context *ctx = data;
   struct pectin_counter_storage storage = rp_counters(ctx->ps, ctx->err, ctx->err_size);
   storage.selected = &ctx->draw.counter_bo;
   storage.at = &ctx->draw.counter_offset;
   return storage;
}

static bool
rp_draw_vertices(struct rp_draw_context *ctx)
{
   const struct mfrp_draw_state *st = ctx->st;
   const struct mfrp_draw *dr = ctx->dr;
   struct mfrp_pipeline *p = st->pipeline;
   struct mf_draw *d = &ctx->draw;
   d->prim_type = ctx->prim.kind;
   d->first_vertex = dr->vertex_start;
   d->vertex_count = dr->vertex_count;
   d->instance_count = dr->instance_count;
   d->first_instance = dr->base_instance;
   d->base_vertex = dr->base_vertex;
   d->opengl_depth = p->opengl;
   d->line_width = st->line_width;
   d->point_size = st->point_size;
   d->has_sample_mask = p->has_sample_mask;
   d->sample_mask = p->sample_mask;
   d->sample_coverage = p->sample_coverage;
   return true;
}

static struct pectin_draw_limits
rp_draw_limits(void *data)
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pass *ps = ctx->ps;
   _Static_assert(MF_MAX_JOB_BOS == 64 && RP_MAX_SHADOWS == 32, "Rust draw capacity");
   _Static_assert(RP_BOUND_DRAWS == 64 && MF_MAX_DRAW_TEXTURES <= 32, "draw bounds and texture capacity");
   return (struct pectin_draw_limits){
      .state = ctx->st, .units = ctx->v->units,
      .depth = ps->zs[0].surf.bo, .stencil = ps->zs[1].surf.bo,
      .draws = ps->job.draw_count, .count = ctx->v->nunits,
      .has_depth = ps->has_depth, .has_stencil = ps->has_stencil,
   };
}

static void
rp_draw_trace_texture(void *data, uint32_t u, const struct pectin_tmu_binding *binding)
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_draw_state *st = ctx->st;
   struct mfrp_pipeline *p = st->pipeline;
   const struct rp_unit *un = &ctx->v->units[u];
   const struct mfcs_texture *bt = &st->fs.textures[un->tex];
   if (!binding) {
      snprintf(ctx->err, ctx->err_size, "%s: texture %u changed format", p->name, un->tex);
      return;
   }
   if (g_log) {
      const struct sampler_key *sk = binding->sampled ? &ctx->samplers[un->smp] : NULL;
      logf_("mfrp:   unit %u: tex %u fmt %u %ux%u pitch %u off %u handle %u, smp %d min %d mag %d addr %d/%d norm %d",
            u, un->tex, bt->pixel_format, bt->width, bt->height, bt->pitch, bt->offset, bt->handle,
            sk ? un->smp : -1, sk ? sk->min_linear : -1, sk ? sk->mag_linear : -1,
            sk ? sk->addr_s : -1, sk ? sk->addr_t : -1, sk ? sk->normalized : -1);
   }
}

static void
rp_draw_bind_texture(void *data, uint32_t u, const struct pectin_tmu_binding *binding, const struct mf_surface *surface)
{
   struct rp_draw_context *ctx = data;
   struct mf_texture_binding *tb = &ctx->draw.textures[u];
   tb->surface = surface;
   if (surface)
      rp_sampler_state(tb, binding->state);
}

static void
rp_draw_fixed(void *data, uint32_t slot, struct pectin_fixed_layout layout)
{
   struct rp_draw_context *ctx = data;
   const struct mf_draw *d = &ctx->draw;
   ctx->ps->qc[slot] = (struct rp_qc_bounds){
      .strip = layout.strip,
      .vertex = d->vb.bo, .matrix = ctx->ubos[2], .index = d->index_bo,
      .voff = d->vb.offset, .moff = ctx->offs[2], .ioff = d->index_offset, .n = ctx->dr->vertex_count,
      .index_bytes = layout.index_bytes, .vertex_bytes = layout.vertex_bytes
   };
}

static void
rp_draw_report(struct rp_draw_context *ctx, uint32_t error)
{
   const struct mfrp_pipeline *p = ctx->st->pipeline;
   struct mfrp_pass *ps = ctx->ps;
   char *err = ctx->err;
   size_t err_size = ctx->err_size;
   switch (error) {
   case RP_DRAW_BAD_STENCIL:
      snprintf(err, err_size, "%s: [[stencil]] is supported with passing tests and the operation replace only", p->name);
      break;
   case RP_DRAW_BAD_FORMAT:
      snprintf(err, err_size, "BGR10_XR pipeline and render pass formats must match");
      break;
   case RP_DRAW_BAD_SAMPLES:
      snprintf(err, err_size, "%s: pipeline rasterises %u sample%s per pixel, the pass's attachments have %u", p->name,
               p->samples, p->samples == 1 ? "" : "s", ps->samples);
      break;
   case RP_DRAW_BAD_TARGETS:
      snprintf(err, err_size, "%s: pipeline has %u colour attachments, the pass %u", p->name, p->nrt, ps->job.nrt);
      break;
   case RP_DRAW_TOO_LARGE:
      snprintf(err, err_size, "%s: draw too large for one GPU job", p->name);
      break;
   case RP_DRAW_TOO_MANY_BUFFERS:
      snprintf(err, err_size, "%s: one draw references %u buffers; a V3D job takes at most %u", p->name,
               ctx->referenced_buffers, MF_MAX_JOB_BOS);
      break;
   case RP_DRAW_PARAMETERS_FAILED:
      snprintf(err, err_size, "%s: out of memory", p->name);
      break;
   case RP_DRAW_UPLOAD_FAILED:
      snprintf(err, err_size, "%s: out of upload memory", p->name);
      break;
   case RP_DRAW_WRAP_FAILED:
      snprintf(err, err_size, "out of memory");
      break;
   case RP_DRAW_MISSING_INDEX:
      snprintf(err, err_size, "%s: index buffer has no GPU memory", p->name);
      break;
   case RP_DRAW_ENCODING_FAILED:
      snprintf(err, err_size, "%s: draw encoding failed", p->name);
      break;
   }
}

static uint32_t
rp_draw_step(void *data, uint8_t step, uint32_t arg)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   struct mf_draw *d = &ctx->draw;
   switch (step) {

   case RP_DRAW_LOCK:
      pthread_mutex_lock(&g_lock);
      return true;
   case RP_DRAW_BIND_USED:
      d->used = ctx->used;
      d->used_count = arg;
      return true;

   case RP_DRAW_VERTICES:
      return rp_draw_vertices(ctx);

   case RP_DRAW_BUFFERS:
      d->num_textures = ctx->v->nunits;
      return true;
   case RP_DRAW_MARK_WRITE:
      ps->writes_memory = true;
      return true;

   case RP_DRAW_CLIP:
      ps->qc[arg].clip = (struct mf_rect){d->sc_x0, d->sc_y0, d->sc_x1, d->sc_y1};
      return true;
   case RP_DRAW_REPORT:
      rp_draw_report(ctx, arg);
      return true;
   case RP_DRAW_FINISH:
      if (ctx->v) {
         free(ctx->ubos);
         free(ctx->used);
         free(ctx->offs);
      }
      if (!arg) {
         ps->failed = true;
         logf_("mfrp: draw failed: %s", ctx->err);
      }
      pthread_mutex_unlock(&g_lock);
      return true;
   }
   return false;
}

int
mfrp_draw(struct mfrp_pass *ps, const struct mfrp_draw_state *st, const struct mfrp_draw *dr, char *err,
          size_t err_size)
{
   err[0] = 0;
   struct mfrp_pipeline *p = st->pipeline;
   if (!ps || !p) {
      snprintf(err, err_size, "draw without a pass or pipeline");
      return 0;
   }
   if (!rp_ensure_translated(p, err, err_size))
      return 0;
   const bool attached = ps->nrt && ps->rts[0].surf.bo;
   struct pectin_draw_batch batch = {
      .samples = p->samples, .pass_samples = ps->samples, .targets = p->nrt, .layers = ps->layers,
      .first_attached = attached, .pass_format = attached ? ps->rts[0].surf.format : 0,
      .pipeline_format = p->rt_fmt[0],
      .reads_addresses = {p->vs.info.reads_addresses, p->fs.info.reads_addresses},
      .vertex_read_only = p->vs.read_only, .fragment_read_only = p->fs.read_only,
      .fixed_position = p->qc_fixed_position, .stencil = p->fs.info.writes_stencil && st->stencil_enabled,
   };
   struct mfrp_draw_state step;
   if (batch.stencil) {
      step = *st;
      batch.front_compare = st->stencil_front.compare;
      batch.back_compare = st->stencil_back.compare;
      batch.front_pass = st->stencil_front.pass;
      batch.back_pass = st->stencil_back.pass;
      batch.depth_compare = st->depth_compare;
      batch.depth_bounds = st->depth_bounds;
      batch.front_mask = st->stencil_front.write_mask;
      batch.back_mask = st->stencil_back.write_mask;
      batch.depth_write = st->depth_write;
   }
   struct rp_draw_context ctx;
   ctx.ps = ps;
   ctx.st = batch.stencil ? &step : st;
   ctx.stencil = &step;
   ctx.dr = dr;
   ctx.err = err;
   ctx.err_size = err_size;
   static const struct pectin_draw_ops ops = {
      .stencil = rp_draw_stencil, .perform = rp_draw_step, .limits = rp_draw_limits,
      .inputs = rp_draw_inputs,
      .tables = rp_draw_tables, .arena = rp_draw_arena,
      .attach = rp_draw_attach, .bindings = rp_draw_bindings, .targets = rp_draw_targets,
      .viewport = rp_draw_viewport, .counter = rp_draw_counter, .raster = rp_draw_raster,
      .slots = rp_draw_slots, .fixed = rp_draw_fixed,
      .split = rp_draw_split, .completion = &rp_completion_ops,
      .variants = &rp_variant_ops, .selection = rp_draw_selection,
      .trace_texture = rp_draw_trace_texture, .bind_texture = rp_draw_bind_texture, .used = rp_draw_used_storage,
   };
   struct shadow_request request = {.pass = ps, .err = err, .err_size = err_size};
   const struct pectin_draw_recording recording = {dr, &ps->job, &ctx.draw, &ps->njobs, &ctx.referenced_buffers};
   return pectin_render_encode(batch, recording, &ctx, &ops, &request, &shadow_ops);
}

void
mfrp_ws_bound_draws(struct mfrp_pass *ps, mfrp_ws_lookup lookup, void *ctx)
{
   _Static_assert(RP_BOUND_DRAWS == 64, "Rust WindowServer draw limit");
   if (!ps || !lookup || ps->failed)
      return;
   struct mf_job *job = &ps->job;
   const struct pectin_pass_bounds bounds = {
      .shape = rp_job_shape(ps), .width = ps->width, .height = ps->height,
      .count = job->draw_count, .bbox_only = job->render_bbox_only, .draws = ps->qc,
      .job = job, .tile_cover = &job->tile_cover, .lookup = lookup, .context = ctx,
   };
   (void)pectin_bound_draws(&bounds);
}

uint32_t
mfrp_debug_pass_barriers(const struct mfrp_pass *ps)
{
   return ps ? ps->barriers : 0;
}

int
mfrp_pass_barrier(struct mfrp_pass *ps, char *err, size_t err_size)
{
   err[0] = 0;
   if (!ps) {
      snprintf(err, err_size, "barrier outside a render pass");
      return 0;
   }
   pthread_mutex_lock(&g_lock);
   struct rp_completion job = {.pass = ps, .reason = MF_RP_BARRIER, .err = err, .err_size = err_size};
   const bool ok = pectin_complete_barrier(&ps->failed, &ps->barriers, &ps->job.draw_count,
                                            ps->prepare_split != NULL, &job, &rp_completion_ops, err, err_size);
   pthread_mutex_unlock(&g_lock);
   return ok;
}

int
mfrp_pass_set_zs_store(struct mfrp_pass *ps, uint8_t stencil, uint8_t store)
{
   return ps && pectin_set_aspect_store(&ps->zs, &ps->job.zs, &ps->zs_scratch, stencil, store);
}

static struct mf_rt_target *
rp_lock_colors(void *context, uint32_t *count)
{
   struct mfrp_pass *ps = context;
   pthread_mutex_lock(&g_lock);
   *count = ps->job.nrt;
   return ps->job.rt;
}

int
mfrp_pass_set_color_store(struct mfrp_pass *ps, unsigned index, uint8_t store, uint8_t resolve, char *err,
                          size_t err_size)
{
   err[0] = 0;
   const struct pectin_pass_diagnostic reason =
      pectin_set_color_store(ps ? ps->rts : NULL, ps ? ps->resolve_surf : NULL, ps ? ps->nrt : 0,
                             index, store, resolve, ps, rp_lock_colors);
   if (reason.text[0]) {
      snprintf(err, err_size, "%s", reason.text);
      return 0;
   }
   pthread_mutex_unlock(&g_lock);
   return 1;
}

static struct pectin_colors
rp_color_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_colors){rp_job_shape(ps), job->root != NULL, ps->failed, ps->rts, ps->output.sid};
}

static struct pectin_cache_mip
rp_cache_mip(void *data, uint32_t index)
{
   const struct rp_completion *job = data;
   return shadow_cache_mip(&job->pass->rts[index].surf, job->root, job->next_gen);
}

static void
rp_setup_error(void *data, bool restart)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   if (restart)
      snprintf(job->err, job->err_size, "render job set-up failed (%ux%u, %u targets)", ps->width, ps->height, ps->nrt);
   else
      snprintf(job->err, job->err_size, "out of GPU memory for depth/stencil between jobs (%ux%u)", ps->width, ps->height);
}

static struct pectin_depth
rp_depth_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_depth){ps->job.zs, ps->zs_scratch};
}

static bool
rp_finish_step(void *data, uint8_t step)
{
   struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   switch (step) {
   case RP_PREPARE_MIRRORS:
      ps->prepare_split(ps->prepare_ctx);
      return true;
   case RP_ENCODE:
      snprintf(job->err, job->err_size, "render job encoding failed (%u BOs)", job->bos);
      return false;
   case RP_SUBMIT:
      snprintf(job->err, job->err_size, "render job submit failed (kr 0x%x)", rp_last_kr());
      return false;
   case RP_VISIBILITY:
      snprintf(job->err, job->err_size, "visibility results could not be read back");
      return false;
   case RP_RESTART:
      logf_("mfrp: pass %ux%u split: job %u ran %u draws, %u BOs", ps->width, ps->height, ps->njobs,
            job->draws, job->bos);
      return true;

   default: abort();
   }
}

static const struct pectin_completion_ops rp_completion_ops = {
   .last_us = rp_last_job_us,
   .perform = rp_finish_step, .cursor = rp_copy_cursor, .copies = &rp_copy_ops,
   .submit = rp_in_flight,
   .share = rp_share_state, .queue = rp_queue_state, .pending = &rp_pending_ops, .recording = rp_recording,
   .publish = rp_publish_submission,
   .preserve = rp_preserve, .targets = rp_job_targets,
   .colors = rp_color_state, .mip = rp_cache_mip, .setup_error = rp_setup_error,
   .depth = rp_depth_state, .visibility = rp_visibility,
#if PECTIN_GRAPHICS_DIAGNOSTICS
   .fail_ticket = rp_fail_ticket,
#endif
};

int
mfrp_pass_end(struct mfrp_pass *ps, uint64_t *gpu_us, char *err, size_t err_size)
{
   return mfrp_pass_end_mip(ps, NULL, 0, gpu_us, err, err_size);
}

int
mfrp_pass_end_mip(struct mfrp_pass *ps, const struct mfcs_texture *root, uint64_t next_gen,
                  uint64_t *gpu_us, char *err, size_t err_size)
{
   err[0] = 0;
   if (gpu_us)
      *gpu_us = 0;
   if (!ps)
      return 0;
   pthread_mutex_lock(&g_lock);
   struct rp_completion job = {
      .pass = ps, .reason = MF_RP_FINAL, .err = err, .err_size = err_size,
      .root = root, .next_gen = next_gen, .gpu_us = gpu_us,
   };
   const int ok = pectin_complete_pass(root != NULL, &job, &rp_completion_ops);
   const bool queued = ps->shared || ps->receipt;
   logf_("mfrp: pass %ux%u, %u draws in %u job(s), %u BOs in the last: %s (%llu us)", ps->width, ps->height,
         ps->draws_done + ps->job.draw_count, ps->njobs, ps->job.bo_count, ok ? "done" : err,
         (unsigned long long)ps->gpu_us);
   if (!queued) rp_pass_free_locked(ps);
   pthread_mutex_unlock(&g_lock);
   return ok;
}
