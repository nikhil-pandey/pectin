/* mfcs.c - Metal compute pipelines from AIR on V3D 7.1 (CSD). See mfcs.h. */
#include "mfcs.h"
#include "mfcs_dispatch.h"
#include "mfcs_pass.h"
#include "mfcs_render.h"
#include "mfcs_shadow.h"
#include "mfcs_texture.h"
#ifdef PECTIN_COMPILER_COMPARISON
#include "texture_access.h"
#endif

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
#ifdef PECTIN_COMPILER_COMPARISON
#include "texel_fetch.h"
#endif
#include "compiler/nir/nir_serialize.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_control_flow.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/blend.h"
#include "util/box.h"
#include "util/hash_table.h"
#include "util/mesa-blake3.h"
#ifdef PECTIN_COMPILER_COMPARISON
#include "air_bc.h"
#endif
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
#ifdef PECTIN_COMPILER_COMPARISON
static const struct pectin_queue_hooks rp_queue_hooks = {
   .wait = mf_iokit_wait_seqno, .writer = mf_iokit_wait_writer, .note = mf_iokit_note_write,
   .transfer = mf_iokit_submit_tfu_async, .submit = mf_iokit_submit_cl_async, .finish = mf_iokit_finish_cl,
};
#endif
static const struct pectin_render_queue rp_queue = {
   .device = &g_dev, .client = &g_kio_used,
#ifdef PECTIN_COMPILER_COMPARISON
   .hooks = &rp_queue_hooks,
#endif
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

#if 0 /* The Rust compiler allocates and publishes its scratch BO directly. */
static bool
finish_init_locked(void)
{
   g_scratch = mf_bo_create(&g_dev, SCRATCH_SIZE, "mfcs_scratch");
   if (!g_scratch || !g_scratch->map) {
      logf_("mfcs: scratch BO allocation failed");
      return false;
   }
   return true;
}
#endif

int
mfcs_set_shader_cache_dir(const char *dir)
{
   pthread_mutex_lock(&g_lock);
   const int ok = g_ok && mf_device_set_shader_cache_dir(&g_dev, dir);
   pthread_mutex_unlock(&g_lock);
   return ok;
}

#if 0 /* Rust directly enables the V3D cache writer. */
void
mfcs_write_cache_behind(void)
{
   mf_shader_cache_write_behind();
}
#endif

#if 0 /* Retain the original setup order for upstream changes. */
struct cs_backend {
   const struct mf_backend_ops *ops;
   void *backend;
   uint32_t conn;
   bool supplied;
};

static bool
cs_setup_step(void *data, uint8_t step)
{
   const struct cs_backend *setup = data;
   switch (step) {
#if 0 /* Rust clears the old cache after draining the queue. */
   case CS_SETUP_CLEAR_SHADOWS: shadow_cache_clear_locked(); break;
#endif
   case CS_SETUP_BEGIN:
      g_inited = true;
      if (!g_log && getenv("MFCS_LOG"))
         g_log = fopen(getenv("MFCS_LOG"), "a");
      g_kio_used = setup->ops == &mf_iokit_ops ? setup->backend : NULL;
      break;
   case CS_SETUP_ATTACH: return mf_iokit_attach(&g_kio, setup->conn, g_log);
   case CS_SETUP_DEVICE: return mf_device_init(&g_dev, setup->ops, setup->backend);
   case CS_SETUP_SCRATCH: return finish_init_locked();
   case CS_SETUP_READY:
   case CS_SETUP_FAILED:
      g_ok = step == CS_SETUP_READY;
      if (!setup->supplied)
         logf_("mfcs: init conn 0x%x -> %s", setup->conn, g_ok ? "ready" : "failed");
      break;
   case CS_SETUP_CACHE:
      logf_("mfcs: disk cache %s", mf_device_use_user_cache(&g_dev) ? "enabled" : "unavailable");
      break;
   default: abort();
   }
   return true;
}
#endif

#if 0 /* Rust publishes setup status and opens the diagnostic stream. */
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
#endif
static int
cs_initialize(struct pectin_cs_backend setup)
{
   pthread_mutex_lock(&g_lock);
   setup.device = &g_dev;
   setup.scratch = &g_scratch;
   setup.initialized = &g_inited;
   setup.ready = &g_ok;
   setup.stream = &g_log;
   setup.client = &g_kio_used;
   setup.iokit = &mf_iokit_ops;
   const bool ok = pectin_cs_initialize(&setup, logf_, &rp_pending_ops);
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

/* ---- formats -------------------------------------------------------------- */

#ifdef PECTIN_COMPILER_COMPARISON
static const struct fmt_desc *
fmt_lookup(uint32_t mtl)
{
   return pectin_texture_format(mtl);
}

static bool
fmt_is_int(const struct fmt_desc *f)
{
   return f && f->integer;
}

static bool
fmt_is_tmu_only(const struct fmt_desc *f)
{
   return f && f->tmu_only;
}
#endif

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

/* The immutable prefix ends before the sampling override and variant list. */
_Static_assert(_Alignof(struct mfcs_pipeline) == 8 && offsetof(struct mfcs_pipeline, tmpl) == 0 &&
               offsetof(struct mfcs_pipeline, info) == 8 && offsetof(struct mfcs_pipeline, name) == 712 &&
               offsetof(struct mfcs_pipeline, usage) == 840 && offsetof(struct mfcs_pipeline, exact_tex_mask) == 872,
               "compute pipeline metadata");
_Static_assert(sizeof(struct mfcs_arg_resource) == 8 && _Alignof(struct mfcs_arg_resource) == 4 &&
               offsetof(struct mfcs_arg_resource, offset) == 0 && offsetof(struct mfcs_arg_resource, buffer) == 4 &&
               offsetof(struct mfcs_arg_resource, slot) == 5 && offsetof(struct mfcs_arg_resource, sampler) == 6,
               "argument buffer resource");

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

#if 0 /* Rust collects resource and control-flow information while creating the pipeline. */
/* Project Mesa instructions into the resource operands needed by the Rust planner. */
static void
scan_template(struct mfcs_pipeline *p)
{
   struct pectin_cs_usage *u = &p->usage;
   *u = pectin_cs_usage(p->tmpl->info.shared_size, p->info.tg_buffer_mask);
   nir_foreach_function_impl(impl, p->tmpl) {
      struct wg_context ctx = {.impl = impl, .scan = WG_BARRIERS};
      const struct wg_control flow = pectin_workgroup_control(&wg_ops, &ctx);
      pectin_cs_barriers(u, flow.barrier, flow.in_loop, flow.bad_jump);
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type == nir_instr_type_tex) {
               nir_tex_instr *t = nir_instr_as_tex(instr);
               const uint8_t op = t->op == nir_texop_txs || t->op == nir_texop_query_levels ? PECTIN_CS_QUERY
                                : t->op == nir_texop_txf || t->op == nir_texop_txf_ms ? PECTIN_CS_FETCH
                                : PECTIN_CS_SAMPLE;
               pectin_cs_track(u, op, true, t->texture_index, op == PECTIN_CS_SAMPLE ? t->sampler_index : 0, NULL);
               continue;
            }
            if (instr->type != nir_instr_type_intrinsic)
               continue;
            nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
            const nir_src *index = NULL;
            const char *name = NULL;
            uint8_t op;
            switch (in->intrinsic) {
            case nir_intrinsic_load_ubo:
            case nir_intrinsic_load_ssbo:
            case nir_intrinsic_get_ssbo_size:
               op = PECTIN_CS_BUFFER_READ;
               index = &in->src[0];
               break;
            case nir_intrinsic_store_ssbo:
            case nir_intrinsic_ssbo_atomic:
            case nir_intrinsic_ssbo_atomic_swap:
               op = PECTIN_CS_BUFFER_WRITE;
               index = &in->src[in->intrinsic == nir_intrinsic_store_ssbo ? 1 : 0];
               break;
            case nir_intrinsic_image_store:
               op = PECTIN_CS_IMAGE_STORE;
               index = &in->src[0];
               break;
            case nir_intrinsic_load_local_invocation_id:
            case nir_intrinsic_load_local_invocation_index:
            case nir_intrinsic_load_workgroup_id:
            case nir_intrinsic_load_num_workgroups:
            case nir_intrinsic_load_workgroup_size:
            case nir_intrinsic_barrier:
            case nir_intrinsic_load_shared:
            case nir_intrinsic_store_shared:
               op = PECTIN_CS_LOCAL;
               break;
            case nir_intrinsic_load_subgroup_id:
            case nir_intrinsic_load_num_subgroups:
            case nir_intrinsic_load_subgroup_invocation:
            case nir_intrinsic_load_subgroup_size:
               op = PECTIN_CS_SUBGROUP;
               break;
            default:
               op = PECTIN_CS_OTHER;
               name = nir_intrinsic_infos[in->intrinsic].name;
               break;
            }
            const bool fixed = index && nir_src_is_const(*index);
            pectin_cs_track(u, op, fixed, fixed ? (uint32_t)nir_src_as_uint(*index) : 0, 0, name);
         }
      }
   }
}
#endif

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

#if 0 /* Retain both resource scans for upstream comparison. */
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

#if 0 /* Rust classifies the raw Mesa operands below. */
static bool
cs_next_access(struct cs_scan *scan, struct cs_access *out)
{
   nir_instr *instr;
   while ((instr = scan_next_instruction(&scan->walk))) {
      if (instr->type == nir_instr_type_tex) {
         nir_tex_instr *t = nir_instr_as_tex(instr);
         const uint8_t op = t->op == nir_texop_txs || t->op == nir_texop_query_levels ? PECTIN_CS_QUERY
                          : t->op == nir_texop_txf || t->op == nir_texop_txf_ms ? PECTIN_CS_FETCH
                          : PECTIN_CS_SAMPLE;
         *out = (struct cs_access){ .op = op, .fixed = true, .index = t->texture_index,
                                   .sampler = op == PECTIN_CS_SAMPLE ? t->sampler_index : 0 };
         return true;
      }
      if (instr->type != nir_instr_type_intrinsic)
         continue;
      nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
      const nir_src *index = NULL;
      const char *name = NULL;
      uint8_t op;
      switch (in->intrinsic) {
      case nir_intrinsic_load_ubo:
      case nir_intrinsic_load_ssbo:
      case nir_intrinsic_get_ssbo_size:
         op = PECTIN_CS_BUFFER_READ;
         index = &in->src[0];
         break;
      case nir_intrinsic_store_ssbo:
      case nir_intrinsic_ssbo_atomic:
      case nir_intrinsic_ssbo_atomic_swap:
         op = PECTIN_CS_BUFFER_WRITE;
         index = &in->src[in->intrinsic == nir_intrinsic_store_ssbo ? 1 : 0];
         break;
      case nir_intrinsic_image_store:
         op = PECTIN_CS_IMAGE_STORE;
         index = &in->src[0];
         break;
      case nir_intrinsic_load_local_invocation_id:
      case nir_intrinsic_load_local_invocation_index:
      case nir_intrinsic_load_workgroup_id:
      case nir_intrinsic_load_num_workgroups:
      case nir_intrinsic_load_workgroup_size:
      case nir_intrinsic_barrier:
      case nir_intrinsic_load_shared:
      case nir_intrinsic_store_shared:
         op = PECTIN_CS_LOCAL;
         break;
      case nir_intrinsic_load_subgroup_id:
      case nir_intrinsic_load_num_subgroups:
      case nir_intrinsic_load_subgroup_invocation:
      case nir_intrinsic_load_subgroup_size:
         op = PECTIN_CS_SUBGROUP;
         break;
      default:
         op = PECTIN_CS_OTHER;
         name = nir_intrinsic_infos[in->intrinsic].name;
         break;
      }
      const bool fixed = index && nir_src_is_const(*index);
      *out = (struct cs_access){ .name = name, .op = op, .fixed = fixed,
                                .index = fixed ? (uint32_t)nir_src_as_uint(*index) : 0 };
      return true;
   }
   return false;
}
#endif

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
#else
#include "../../crates/graphics-compiler/native/resource_pass.h"
#endif

struct mfcs_pipeline *
mfcs_pipeline_create(const void *bitcode, size_t size, const char *name,
                     const struct mf_air_constants *constants, char *err, size_t err_size)
{
   return mfcs_pipeline_create_linked(bitcode, size, name, constants, NULL, 0, err, err_size);
}

struct cs_creation {
#if 0 /* Rust borrows the complete source record. */
   const void *bitcode;
   size_t size;
   const char *name;
   const struct mf_air_constants *constants;
#endif
   struct pectin_cs_source source;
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

#if 0 /* The Rust creator owns the translated constants. */
static struct pectin_air_stage
cs_begin_translation(void *storage)
{
   struct cs_creation *job = storage;
   struct mfcs_pipeline *p = job->pipeline;
   pthread_mutex_lock(&g_lock);
   return (struct pectin_air_stage){ &g_dev, job->bitcode, job->size, job->name, job->constants, job->linked,
                                    job->linked_count, job->opencl, &p->info, &p->tmpl, job->err, job->err_size };
}
#endif
static struct pectin_air_stage
cs_begin_translation(void *storage, const struct mf_air_constants *constants)
{
   struct cs_creation *job = storage;
   struct mfcs_pipeline *p = job->pipeline;
   pthread_mutex_lock(&g_lock);
   return (struct pectin_air_stage){ &g_dev, job->source.bitcode, job->source.size, job->source.name, constants,
                                    job->linked, job->linked_count, job->opencl, &p->info, &p->tmpl,
                                    job->err, job->err_size };
}

static void
compiler_unlock(void)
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

#if 0 /* Rust opens, writes and closes the requested dump. */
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
#endif
#if 0 /* Rust owns template validation, publication and failure cleanup. */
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
#if 0 /* Rust owns dump selection, numbering and path formatting. */
   case CS_PIPELINE_DUMP: {
      /* Keep requested kernel bitcode for translation off the board. */
      const char *dump = getenv("MFCS_DUMP");
      if (dump && !strchr(name, '/')) {
         static int serial;
         char path[512];
         snprintf(path, sizeof(path), "%s/%03d-%s.bc", dump, __atomic_fetch_add(&serial, 1, __ATOMIC_RELAXED), name);
         FILE *f = fopen(path, "wx");
         if (f) {
            fwrite(job->bitcode, 1, job->size, f);
            fclose(f);
         }
      }
      break;
   }
#endif
   case CS_PIPELINE_ALLOCATE:
      job->pipeline = calloc(1, sizeof(*p));
      if (!job->pipeline)
         snprintf(job->err, job->err_size, "out of memory");
      return job->pipeline != NULL;
#if 0 /* Rust translates and records setup time while holding g_lock. */
   case CS_PIPELINE_TRANSLATE: {
      struct mf_air_varyings vary;
      memset(&vary, 0, sizeof(vary));
      pthread_mutex_lock(&g_lock);
      const uint64_t start = mf_perf_now_ns();
      p->tmpl = mf_air_to_nir_linked(&g_dev, job->bitcode, job->size, name, job->constants,
                                     (const struct mf_air_linked_function *)job->linked, job->linked_count,
                                     job->opencl, &vary, &p->info, job->err, job->err_size);
      mf_perf_record_setup(mf_perf_now_ns() - start, 0);
      pthread_mutex_unlock(&g_lock);
      return p->tmpl != NULL;
   }
#endif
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
#if 0 /* The creation driver collects usage after copying the name. */
      scan_template(p);
      return p->usage.bar_in_loop;
#endif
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

#endif

static struct mfcs_pipeline *
cs_allocate_template(void *data)
{
   struct cs_creation *job = data;
   job->pipeline = calloc(1, sizeof(*job->pipeline));
   return job->pipeline;
}

static struct pectin_cs_template
cs_template_fields(struct mfcs_pipeline *p)
{
   _Static_assert(MESA_SHADER_COMPUTE == 5 && sizeof(p->name) == 128, "compute stage and name");
   return (struct pectin_cs_template){
      p->name, p->tmpl, &p->usage, p->info.stage, p->info.instructions, p->info.buffer_mask, p->info.inline_sampler_count,
   };
}

#if 0 /* Rust selects the optional shader print. */
static void
cs_print_template(void *shader)
{
   if (g_log && getenv("MFCS_LOG_NIR"))
      nir_print_shader(shader, g_log);
}
#endif
#if 0 /* Rust handles the input table, errors and returned pipeline together. */
static struct mfcs_pipeline *
pipeline_create(const void *bitcode, size_t size, const char *name, const struct mf_air_constants *constants,
                const struct mfrp_linked_function *linked, unsigned linked_count, bool opencl, char *err, size_t err_size)
{
   err[0] = 0;
   struct cs_creation job = {
      .bitcode = bitcode, .size = size, .name = name, .constants = constants, .linked = linked,
      .linked_count = linked_count, .opencl = opencl, .err = err, .err_size = err_size,
   };
   static const struct pectin_cs_creation ops = {
      .dump = cs_dump, .allocate = cs_allocate_template, .begin = cs_begin_translation, .end = compiler_unlock,
      .fields = cs_template_fields, .analysis = &cs_analysis, .print = cs_print_template, .log = logf_,
   };
   return pectin_cs_create(g_ok, &job, name, err, err_size, &ops) ? job.pipeline : NULL;
}
#endif
static struct mfcs_pipeline *
pipeline_create(const void *bitcode, size_t size, const char *name, struct pectin_cs_constants constants,
                const struct mfrp_linked_function *linked, unsigned linked_count, bool opencl, char *err, size_t err_size)
{
   struct cs_creation job = {
      .source = { bitcode, size, name, constants }, .linked = linked,
      .linked_count = linked_count, .opencl = opencl, .err = err, .err_size = err_size,
   };
   static const struct pectin_cs_creation ops = {
      .stream = &g_log, .allocate = cs_allocate_template, .begin = cs_begin_translation, .end = compiler_unlock,
      .fields = cs_template_fields, .analysis = &cs_analysis, .print = nir_print_shader, .log = logf_,
   };
   return pectin_cs_create(g_ok, &job, &job.source, err, err_size, &ops);
}

struct mfcs_pipeline *
mfcs_pipeline_create_linked(const void *bitcode, size_t size, const char *name,
                            const struct mf_air_constants *constants, const struct mfrp_linked_function *linked,
                            unsigned linked_count, char *err, size_t err_size)
{
#if 0 /* Forward the packed table through the creation inputs. */
   return pipeline_create(bitcode, size, name, constants, linked, linked_count, false, err, err_size);
#endif
   return pipeline_create(bitcode, size, name, (struct pectin_cs_constants){ .packed = constants },
                          linked, linked_count, false, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_opencl(const void *bitcode, size_t size, const char *name, char *err, size_t err_size)
{
#if 0 /* OpenCL has no function constants. */
   return pipeline_create(bitcode, size, name, NULL, NULL, 0, true, err, err_size);
#endif
   return pipeline_create(bitcode, size, name, (struct pectin_cs_constants){0}, NULL, 0, true, err, err_size);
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
#if 0 /* Pack the selected rows directly during Rust pipeline creation. */
   struct mf_air_constants c;
   const bool supplied = fc_set && pectin_pack_constants(fc_set, fc_val, false, &c);
   return mfcs_pipeline_create(bitcode, size, name, supplied ? &c : NULL, err, err_size);
#endif
   const struct pectin_cs_constants constants = { .set = fc_set, .values = fc_val };
   return pipeline_create(bitcode, size, name, constants, NULL, 0, false, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_raw(const void *bitcode, size_t size, const char *name,
                         const uint64_t fc_set[2], const uint8_t fc_bytes[128][16],
                         char *err, size_t err_size)
{
#if 0 /* Pack the selected rows directly during Rust pipeline creation. */
   struct mf_air_constants c;
   const bool supplied = fc_set && fc_bytes && pectin_pack_constants(fc_set, fc_bytes, true, &c);
   return mfcs_pipeline_create(bitcode, size, name, supplied ? &c : NULL, err, err_size);
#endif
   const struct pectin_cs_constants constants = { .set = fc_set, .values = fc_bytes, .raw = true };
   return pipeline_create(bitcode, size, name, constants, NULL, 0, false, err, err_size);
}

#if 0 /* Rust walks the list and releases the template after unlocking. */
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
#endif
static struct pectin_cs_node
cs_inspect_variant(struct variant *v)
{
   return (struct pectin_cs_node){v->next, &v->key, &v->cp, v->ok};
}

void
mfcs_pipeline_destroy(struct mfcs_pipeline *p)
{
   if (!p)
      return;
   pthread_mutex_lock(&g_lock);
   pectin_cs_destroy(p, p->variants, p->tmpl, &g_dev, cs_inspect_variant, compiler_unlock, ralloc_free);
}

_Static_assert(V3D_MAX_WG == 256 && MFCS_MAX_COARSEN_WG == 1024, "Rust workgroup limits");
_Static_assert(sizeof(struct mfcs_properties) == 24 && _Alignof(struct mfcs_properties) == 8 &&
               offsetof(struct mfcs_properties, advertised) == 0 && offsetof(struct mfcs_properties, capacity) == 4 &&
               offsetof(struct mfcs_properties, reported) == 8 && offsetof(struct mfcs_properties, execution_width) == 12 &&
               offsetof(struct mfcs_properties, imageblock) == 16, "compute pipeline properties");

#if 0 /* Rust reads the published pipeline metadata directly. */
struct mfcs_properties
mfcs_pipeline_properties(const struct mfcs_pipeline *p, size_t requested, size_t width, size_t height)
{
   _Static_assert(V3D_MAX_WG == 256 && MFCS_MAX_COARSEN_WG == 1024, "Rust workgroup limits");
   return pectin_cs_properties(p ? &p->usage : NULL, p ? p->info.imageblock_pixel_bytes : 0, requested, width, height);
}

uint32_t
mfcs_pipeline_max_threads(const struct mfcs_pipeline *p)
{
#if 0 /* Retain the native thread limit from before 212bf17. */
   /* with SIMD-group operations larger groups work (MetalPerformanceShaders dispatches 2 x 256 without
    * asking), but an app that asks gets the size the hardware runs in one go */
   return p && (p->usage.retile_ok || (p->usage.coarsen_ok && !p->usage.has_subgroup)) ? MFCS_MAX_COARSEN_WG : V3D_MAX_WG;
#else
   return mfcs_pipeline_properties(p, 0, 0, 0).advertised;
#endif
}

uint32_t
mfcs_pipeline_most_threads(const struct mfcs_pipeline *p)
{
#if 0 /* Retain the native thread limit from before 212bf17. */
   return p && (p->usage.retile_ok || p->usage.coarsen_ok) ? MFCS_MAX_COARSEN_WG : V3D_MAX_WG;
#else
   return mfcs_pipeline_properties(p, 0, 0, 0).capacity;
#endif
}
#endif
uint32_t
mfcs_pipeline_static_shared(const struct mfcs_pipeline *p)
{
   return p ? p->tmpl->info.shared_size : 0;
}

#if 0 /* The AIR translator supplies these read-only queries to Rust. */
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
#endif
void
mfcs_pipeline_set_exact_sampling(struct mfcs_pipeline *p, uint32_t tex_mask)
{
   if (p)
      p->exact_tex_mask = tex_mask;
}

#ifdef PECTIN_COMPILER_COMPARISON
static bool
tmu_inexact_format(const struct fmt_desc *f)
{
   return f && f->inexact;
}
#endif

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
tex_mem_load(nir_builder *b, const struct lower_ctx *lc, unsigned ncomp, unsigned t, nir_def *addr,
             unsigned align)
{
   if (lc->ubo)
      return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, (int)(lc->tex_mem_base + t)), addr, .align_mul = align,
                          .align_offset = 0, .range_base = 0, .range = ~0u);
   return nir_load_ssbo(b, ncomp, 32, nir_imm_int(b, MFCS_TEX_SSBO_BASE + (int)t), addr, .align_mul = align,
                        .align_offset = 0);
}

static nir_def *
param(nir_builder *b, unsigned byte_off, unsigned ncomp)
{
   return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, MFCS_PARAM_UBO), nir_imm_int(b, (int)byte_off),
                       .align_mul = 16, .align_offset = byte_off % 16, .range_base = 0, .range = ~0u);
}

#ifdef PECTIN_COMPILER_COMPARISON
static const struct fmt_desc *
slot_fmt(const struct lower_ctx *lc, unsigned t)
{
   if (t >= MFCS_MAX_TEXTURES || !lc->tex_fmt[t])
      return NULL;
   return pectin_texture_slot(lc->tex_fmt[t]);
}
#endif

static bool
def_is_const_zero(const nir_def *d)
{
   if (!d || nir_def_instr(d)->type != nir_instr_type_load_const)
      return false;
   return nir_instr_as_load_const(nir_def_instr(d))->value[0].u32 == 0;
}

/* Render stages' mip table: after the parameter slots, per table slot (rp_mip_slot) 16
 * entries of 16 bytes - levels 0..14 as kernels have them (width, height, pitch, offset from
 * level 0; levels past the texture's last repeat it) and in entry 15 the last level. Filled by
 * mfrp_draw for the slots a variant uses. */
#define RP_MIP_TABLE 768
#define RP_MIP_SLOT_BYTES 256
/* Independent reference for tests/graphics/texel_reference.inc. */
static inline unsigned
rp_mip_slot(const struct lower_ctx *lc, unsigned t)
{
   const unsigned slot = lc->mip_slot_base + t;
   *lc->mip_used |= 1u << slot;
   return RP_MIP_TABLE + slot * RP_MIP_SLOT_BYTES;
}

#if 0 /* Retain the previous format queries for upstream comparison. */
static uint32_t
uif_param(const struct mfcs_texture *t)
{
   return mf_surface_s8_layout(t->width, t->height, t->kind == MFCS_TEX_2D_MS);
}
#endif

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
#include "../../crates/graphics-compiler/native/nir_pass.h"

#if 0 /* Rust owns texture, store and size lowering. Keep the original traversal for comparison. */
static bool
lower_instr(nir_builder *b, nir_instr *instr, void *data)
{
   struct lower_ctx *lc = data;
   if (instr->type == nir_instr_type_tex) {
      nir_tex_instr *t = nir_instr_as_tex(instr);
      const unsigned slot = t->texture_index;
      const struct fmt_desc *f = slot_fmt(lc, slot);
      const struct pectin_texture_op op = texture_op(t);
      const struct pectin_sample_builder builder = sample_builder(b, lc, f, slot);
      /* AIR's inline sampler indices immediately follow the argument slots. */
      struct sampler_key key = {0};
      if (lc->smp && op.sampler < MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS)
         key = lc->smp[op.sampler];
#if 0 /* The Rust plan now emits memory reads and selects the result channels. */
      const struct pectin_texture_plan plan = pectin_texture_plan(
         op, f, key, lc->units, lc->units ? *lc->nunits : 0, lc->max_units, lc->tmu_forbidden_mask,
         lc->unbound_zero, b->shader->info.stage == MESA_SHADER_COMPUTE);
      b->cursor = nir_before_instr(instr);
      nir_def *res = NULL;
      switch (plan.action) {
      case USE_TMU:
         apply_tmu(builder, lc, t, key, plan);
         return true;
      case TEXTURE_SIZE_QUERY:
         res = pectin_texel_size(builder, nir_get_tex_src(t, nir_tex_src_lod), op.dimension, op.array,
                                 t->def.num_components);
         break;
      case TEXTURE_LEVELS_QUERY:
         res = pectin_texel_levels(builder);
         break;
      case TEXTURE_LOD_QUERY:
         res = lower_sample(builder, t, &key, nir_get_tex_src(t, nir_tex_src_coord));
         break;
      case RETURN_ZERO:
         res = nir_imm_zero(b, t->def.num_components, t->def.bit_size);
         break;
      case MEMORY_FETCH_MS:
      case MEMORY_FETCH:
      case SAMPLE_MEMORY: {
         nir_def *coord = nir_get_tex_src(t, nir_tex_src_coord);
         if (plan.action == MEMORY_FETCH_MS)
            res = pectin_texel_read_ms(builder, coord, nir_get_tex_src(t, nir_tex_src_ms_index));
         else if (plan.action == MEMORY_FETCH)
            res = pectin_texel_read(builder, coord, nir_get_tex_src(t, nir_tex_src_lod), op.dimension, op.array);
         else
            res = lower_sample(builder, t, &key, coord);
         res = pectin_texture_result(op, builder, res, res->num_components, res->bit_size);
         if (res->num_components != t->def.num_components)
            res = nir_resize_vector(b, res, t->def.num_components);
         break;
      }
#else
      b->cursor = nir_before_instr(instr);
      const struct pectin_texture_load load = {
         .op = op, .builder = builder, .key = key, .tex = t,
         .coord = nir_get_tex_src(t, nir_tex_src_coord), .lod = nir_get_tex_src(t, nir_tex_src_lod),
         .ms_index = nir_get_tex_src(t, nir_tex_src_ms_index), .units = lc->units,
         .sample = sample_inputs, .shape = texture_shape,
         .count = lc->units ? *lc->nunits : 0, .capacity = lc->max_units, .forbidden = lc->tmu_forbidden_mask,
         .components = t->def.num_components, .unbound_zero = lc->unbound_zero,
         .compute = b->shader->info.stage == MESA_SHADER_COMPUTE,
      };
      const struct pectin_texture_read read = pectin_lower_texture(&load);
      nir_def *res = read.value;
      switch (read.plan.action) {
      case USE_TMU:
         apply_tmu(builder, lc, t, key, read.plan);
         return true;
      case TEXTURE_SIZE_QUERY:
      case TEXTURE_LEVELS_QUERY:
      case TEXTURE_LOD_QUERY:
         break;
      case RETURN_ZERO:
         res = nir_imm_zero(b, t->def.num_components, t->def.bit_size);
         break;
      case MEMORY_FETCH_MS:
      case MEMORY_FETCH:
      case SAMPLE_MEMORY:
         if (res->num_components != t->def.num_components)
            res = nir_resize_vector(b, res, t->def.num_components);
         break;
#endif
      case NO_SAMPLER:
         snprintf(lc->err, lc->err_size, "sampler %u: no sampler bound", op.sampler);
         break;
      case NO_TEXTURE:
         snprintf(lc->err, lc->err_size, "texture %u: no texture bound or unsupported pixel format", slot);
         break;
      case TMU_REQUIRED:
         snprintf(lc->err, lc->err_size, "texture %u: format %u requires a native 2D TMU read or sample", slot, f->mtl);
         break;
      case BAD_READ:
         snprintf(lc->err, lc->err_size, "texture %u: unsupported read type or operation for format %u", slot, f->mtl);
         break;
      case BAD_GATHER:
         snprintf(lc->err, lc->err_size, "texture %u: gather from a %s texture is not supported", slot,
                  op.dimension == SAMPLE_3D ? "3D" : "1D");
         break;
      case BAD_OPERATION:
         snprintf(lc->err, lc->err_size, "texture %u: texture operation %u is not supported", slot, (unsigned)t->op);
         break;
      }
      if (!res) {
         lc->failed = true;
         return false;
      }
      if (res->bit_size != t->def.bit_size)
         res = nir_u2uN(b, res, t->def.bit_size);
      nir_def_rewrite_uses(&t->def, res);
      nir_instr_remove(instr);
      return true;
   }
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (!lc->ubo && lc->ib_w && in->intrinsic == nir_intrinsic_load_ubo &&
       nir_src_is_const(in->src[0]) && nir_src_as_uint(in->src[0]) == MFCS_PARAM_UBO &&
       nir_src_is_const(in->src[1]) &&
       pectin_cs_imageblock_size(in->def.num_components, in->def.bit_size, nir_src_as_uint(in->src[1]))) {
      b->cursor = nir_before_instr(instr);
      nir_def_replace(&in->def, nir_imm_ivec2(b, (int)lc->ib_w, (int)lc->ib_h));
      return true;
   }
   if (in->intrinsic == nir_intrinsic_load_workgroup_size &&
       pectin_cs_workgroup_size(lc->ubo, lc->local[0], in->def.num_components, in->def.bit_size)) {
      b->cursor = nir_before_instr(instr);
      nir_def_replace(&in->def, nir_imm_ivec3(b, (int)lc->local[0], (int)lc->local[1], (int)lc->local[2]));
      return true;
   }
   if (in->intrinsic != nir_intrinsic_image_store)
      return false;
   /* Render and imageblock stores have no ordinary texture binding to project. */
   const bool subpass = !lc->ubo && nir_intrinsic_image_dim(in) == GLSL_SAMPLER_DIM_SUBPASS;
   const bool bound_slot = !lc->ubo && !subpass;
   const unsigned slot = bound_slot ? nir_src_as_uint(in->src[0]) : 0;
   const struct fmt_desc *f = bound_slot ? slot_fmt(lc, slot) : NULL;
   nir_def *val = NULL;
   bool int_val = false;
   if (f) {
      b->cursor = nir_before_instr(instr);
      val = in->src[3].ssa;
      const nir_alu_type base = nir_alu_type_get_base_type(nir_intrinsic_src_type(in));
      int_val = base == nir_type_uint || base == nir_type_int;
   }
   switch (pectin_image_store(lc->ubo, subpass, f, int_val, val ? val->bit_size : 0)) {
   case STORE_RENDER:
      snprintf(lc->err, lc->err_size, "texture writes from vertex/fragment functions are not supported");
      lc->failed = true;
      return false;
   case STORE_DEFERRED:
      lc->has_ib_flush = true;
      return false;
   case STORE_MISSING:
      snprintf(lc->err, lc->err_size, "texture %u (write): no texture bound or unsupported pixel format", slot);
      lc->failed = true;
      return false;
   case STORE_MISMATCH:
      snprintf(lc->err, lc->err_size, "texture %u (write): %s value for a %s texture", slot,
               int_val ? "integer" : "float", fmt_is_int(f) ? "integer" : "float");
      lc->failed = true;
      return false;
   case STORE_DIRECT: break;
   case STORE_INTEGER: val = nir_u2u32(b, val); break;
   case STORE_FLOAT: val = nir_f2f32(b, val); break;
   default: abort();
   }
   nir_def *coord = in->src[1].ssa, *lod = in->src[4].ssa;
   pectin_texel_write(sample_builder(b, lc, f, slot), coord, lod, val, sample_dimension(nir_intrinsic_image_dim(in)),
                      nir_intrinsic_image_array(in));
   nir_instr_remove(instr);
   return true;
}

#elif defined(PECTIN_COMPILER_COMPARISON)
static bool
lower_instr(nir_builder *b, nir_instr *instr, void *data)
{
   return pectin_test_lower_instr(data, nir_alu_builder(b), instr, &texture_ops);
}
#endif

#if 0 /* Rust now builds the predicate between extraction and reinsertion. */
/* dispatchThreads: threads past the requested count must not run. */
static void
guard_grid(nir_shader *s)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   nir_cf_list body;
   nir_cf_extract(&body, nir_before_impl(impl), nir_after_impl(impl));
   nir_builder b = nir_builder_at(nir_before_impl(impl));
   nir_def *gid = nir_load_global_invocation_id(&b, 32);
   nir_def *lim = param(&b, PARAM_GRID, 3);
   nir_push_if(&b, pectin_cs_grid_guard(&wg_ops, &b, gid, lim));
   nir_cf_reinsert(&body, b.cursor);
   nir_pop_if(&b, NULL);
   nir_progress(true, impl, nir_metadata_none);
}

#endif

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

/* Independent reference for the original imageblock hoist and flush fixtures. */
static inline bool
extract_const_u32(nir_def *d, unsigned comp, uint32_t *out, int depth)
{
   if (!d || depth > 12 || comp >= d->num_components)
      return false;
   nir_instr *in = nir_def_instr(d);
   if (in->type == nir_instr_type_load_const) {
      nir_load_const_instr *lc = nir_instr_as_load_const(in);
      switch (lc->def.bit_size) {
      case 1:  *out = lc->value[comp].b ? 1u : 0u; return true;
      case 8:  *out = lc->value[comp].u8; return true;
      case 16: *out = lc->value[comp].u16; return true;
      case 32: *out = lc->value[comp].u32; return true;
      default: return false;
      }
   }
   if (in->type != nir_instr_type_alu)
      return false;
   nir_alu_instr *alu = nir_instr_as_alu(in);
   switch (alu->op) {
   case nir_op_mov:
   case nir_op_u2u8:
   case nir_op_u2u16:
   case nir_op_u2u32:
   case nir_op_i2i8:
   case nir_op_i2i16:
   case nir_op_i2i32:
      return extract_const_u32(alu->src[0].src.ssa, alu->src[0].swizzle[comp], out, depth + 1);
   case nir_op_vec2:
   case nir_op_vec3:
   case nir_op_vec4:
      return extract_const_u32(alu->src[comp].src.ssa, alu->src[comp].swizzle[0], out, depth + 1);
   default:
      return false;
   }
}

static void
emit_wg_shared_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}

#include "mfcs_hoist.h"

#if 0 /* The comparison entry below runs the complete Rust pass. */
static void
hoist_imageblock_flushes(nir_shader *s, const uint32_t local[3])
{
   struct wg_context ctx = {.shader = s, .impl = nir_shader_get_entrypoint(s)};
   s->info.shared_size = pectin_imageblock_hoist(&wg_ops, &hoist_ops, &ctx, local, s->info.shared_size);
   nir_progress(true, ctx.impl, nir_metadata_none);
   NIR_PASS(_, s, nir_opt_dce);
}

#endif

#include "mfcs_imageblock.h"

#if 0 /* The comparison entry below runs the complete Rust pass. */
static bool
lower_imageblock_flushes(nir_shader *s, struct lower_ctx *lc, uint32_t phys_wg_size,
                         uint32_t ib_shared_base, uint32_t ib_pixel_bytes)
{
   NIR_PASS(_, s, nir_opt_constant_folding);
   NIR_PASS(_, s, nir_opt_algebraic);

   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   nir_intrinsic_instr **flushes = NULL;
   uint32_t nfl = 0, cap = 0;
   nir_foreach_block(blk, impl) {
      nir_foreach_instr(instr, blk) {
         if (is_ib_flush(instr)) {
            if (nfl == cap) {
               cap = cap ? cap * 2 : 8;
               flushes = realloc(flushes, cap * sizeof(*flushes));
            }
            flushes[nfl++] = nir_instr_as_intrinsic(instr);
         }
      }
   }
   if (!nfl) {
      free(flushes);
      return true;
   }

   for (uint32_t fi = 0; fi < nfl; fi++) {
      nir_intrinsic_instr *in = flushes[fi];
      const unsigned slot = nir_src_as_uint(in->src[0]);
      const struct fmt_desc *f = slot_fmt(lc, slot);
      if (!f) {
         snprintf(lc->err, lc->err_size, "texture %u (write): no texture bound or unsupported pixel format", slot);
         lc->failed = true;
         free(flushes);
         return false;
      }
      nir_builder b = nir_builder_at(nir_before_instr(&in->instr));
      const struct pectin_ib_flush flush = {
         .builder = sample_builder(&b, lc, f, slot),
         .ops = &ib_ops,
         .dst_size = in->src[1].ssa, .member = in->src[2].ssa,
         .origin = in->src[3].ssa, .lod = in->src[4].ssa,
         .format = nir_intrinsic_format(in),
         .physical = phys_wg_size, .width = lc->ib_w,
         .base = ib_shared_base, .pixel_bytes = ib_pixel_bytes,
         .coherent = is_parallel_ib_flush(&in->instr),
      };
      if (!pectin_imageblock_flush(&flush)) {
         snprintf(lc->err, lc->err_size, "imageblock flush: unsupported slice format");
         lc->failed = true;
         free(flushes);
         return false;
      }
      nir_instr_remove(&in->instr);
   }

   free(flushes);
   nir_progress(true, impl, nir_metadata_none);
   NIR_PASS(_, s, nir_lower_vars_to_ssa);
   NIR_PASS(_, s, nir_opt_dce);
   NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL);
   return true;
}

#endif

#if 0 /* Rust drives shared memory packing and argument placement. */
/* Mesa carries the original shared address and alignment onto the packed access. */
static bool
pack_16bit_shared_io(nir_builder *b, nir_instr *instr, void *data)
{
   (void)data;
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   const bool store = in->intrinsic == nir_intrinsic_store_shared;
   if (!store && in->intrinsic != nir_intrinsic_load_shared)
      return false;
   nir_def *value = store ? in->src[0].ssa : &in->def;
   const bool full = !store || nir_intrinsic_write_mask(in) == nir_component_mask(value->num_components);
   const unsigned align_mul = nir_intrinsic_align_mul(in);
   const unsigned align_off = nir_intrinsic_align_offset(in);
   const unsigned base = nir_intrinsic_base(in);
   const unsigned words = pectin_cs_packed_words(value->num_components, value->bit_size, full,
                                                 base, align_mul, align_off);
   if (!words)
      return false;

   b->cursor = nir_before_instr(instr);
   if (store) {
      nir_def *packed = pectin_cs_repack(&wg_ops, b, value, words, true);
      nir_store_shared(b, packed, in->src[1].ssa, .base = base, .write_mask = nir_component_mask(words),
                       .align_mul = align_mul, .align_offset = align_off);
      nir_instr_remove(instr);
   } else {
      nir_def *packed = nir_load_shared(b, words, 32, in->src[0].ssa, .base = base,
                                        .align_mul = align_mul, .align_offset = align_off);
      nir_def_replace(value, pectin_cs_repack(&wg_ops, b, packed, words, false));
   }
   return true;
}

#endif

#ifdef PECTIN_COMPILER_COMPARISON
/* The shared-memory offsets of the [[threadgroup(n)]] buffer arguments (air2nir reads them from
 * the parameter block at MF_AIR_TG_PARAM_OFF): constants of the variant. */
struct tg_place {
   struct pectin_cs_placement layout;
   unsigned left;
};

#endif

#if 0 /* Rust visits each constant-buffer load in the original order. */
static bool
place_tg_buffers(nir_builder *b, nir_instr *instr, void *data)
{
   struct tg_place *tp = data;
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic != nir_intrinsic_load_ubo || in->def.bit_size != 32 || !nir_src_is_const(in->src[0]) ||
       nir_src_as_uint(in->src[0]) != MFCS_PARAM_UBO)
      return false;
   /* (the only other reads of the parameter block are mfcs's own texture parameters) */
   if (!nir_src_is_const(in->src[1]))
      return false;
   const int32_t first = pectin_cs_offset_slot(CS_PARAM_TG, nir_src_as_uint(in->src[1]), in->def.num_components);
   if (first < 0) {
      tp->left += first == CS_OFFSET_UNRESOLVED;
      return false;
   }
   b->cursor = nir_before_instr(instr);
   nir_def *c[NIR_MAX_VEC_COMPONENTS];
   for (unsigned i = 0; i < in->def.num_components; i++)
      c[i] = nir_imm_int(b, (int)tp->layout.offsets[first + i]);
   nir_def_replace(&in->def, nir_vec(b, c, in->def.num_components));
   return true;
}

#endif

#if 0 /* The shared compute adapter now supplies these individual Mesa passes. */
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
#endif

#if 0 /* The Rust cache driver analyzes a separate clone before compilation. */
/* does a loop run for a different number of rounds from thread to thread? */
static bool
cs_has_uneven_loop(const nir_shader *tmpl)
{
   nir_shader *c = nir_shader_clone(NULL, tmpl);
   pectin_cs_cleanup(CS_CLEANUP_DIVERGENCE, c, cs_cleanup_pass);
   bool yes = false;
   nir_foreach_function_impl(impl, c) {
      struct wg_context ctx = {.impl = impl, .scan = WG_DIVERGENCE};
      yes = yes || pectin_workgroup_control(&wg_ops, &ctx).uneven;
   }
   ralloc_free(c);
   return yes;
}

#endif

static struct cs_scan_source
cs_clone_for_divergence(struct cs_scan *scan, const nir_shader *tmpl)
{
   nir_shader *shader = nir_shader_clone(NULL, tmpl);
   scan->walk = (struct shader_scan){ .shader = shader };
   return (struct cs_scan_source){ .cursor = scan, .shader = shader };
}

#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_test_cs_scan(const struct pectin_cs_analysis *, void *job);
bool pectin_test_cs_uneven(const struct pectin_cs_analysis *, struct cs_scan_source, bool (*cleanup)(void *, uint8_t));

static void
scan_template(struct mfcs_pipeline *p)
{
   struct cs_creation job = { .pipeline = p };
   pectin_test_cs_scan(&cs_analysis, &job);
}

static bool
cs_has_uneven_loop(const nir_shader *tmpl)
{
   struct cs_scan scan;
   return pectin_test_cs_uneven(&cs_analysis, cs_clone_for_divergence(&scan, tmpl), cs_cleanup_pass);
}
#endif

#if 0 /* Rust emits IDs with the dimensions of the whole workgroup. */
static bool
lower_partial_group(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   const uint32_t *whole = data;
   const bool index = in->intrinsic == nir_intrinsic_load_local_invocation_index;
   if (!index && in->intrinsic != nir_intrinsic_load_global_invocation_id)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def *id = nir_load_local_invocation_id(b);
   nir_def_replace(&in->def, pectin_cs_partial_id(&wg_ops, b, id, whole, index, in->def.bit_size));
   return true;
}

#endif

struct variant_context {
   struct pectin_nir_cursor cursor;
   struct mfcs_pipeline *p;
   const struct variant_key *key;
#if 0 /* Rust owns the cursor. */
   struct variant *v, *next;
#endif
   struct variant *v;
   nir_shader *s;
   struct lower_ctx lc;
   uint32_t tex32;
#if 0 /* Rust owns the lowering timer. */
   uint64_t lower_start;
#endif
   struct cs_scan scan;
   char *err;
   size_t err_size;
};

#if 0 /* Production and comparison now use the same workgroup adapters. */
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
#endif

#include "../../crates/graphics-compiler/native/compute_pass.h"

#ifdef PECTIN_COMPILER_COMPARISON
void pectin_test_imageblock_hoist(const struct pectin_cs_passes *, void *, const uint32_t[3], uint32_t,
                                  void *, bool (*)(void *, uint8_t));
bool pectin_test_imageblock_flush(const struct pectin_cs_passes *, void *, uint32_t,
                                  void *, bool (*)(void *, uint8_t));

static void
hoist_imageblock_flushes(nir_shader *s, const uint32_t local[3])
{
   struct variant_context ctx = {.s = s};
   pectin_test_imageblock_hoist(&cs_passes, &ctx, local, s->info.shared_size, s, cs_cleanup_pass);
}

static bool
lower_imageblock_flushes(nir_shader *s, struct lower_ctx *lc, uint32_t phys_wg_size,
                         uint32_t ib_shared_base, uint32_t ib_pixel_bytes)
{
   struct mfcs_pipeline pipe = {.info = {
      .imageblock_shared_base = ib_shared_base, .imageblock_pixel_bytes = ib_pixel_bytes,
   }};
   struct variant_context ctx = {.p = &pipe, .s = s, .lc = *lc};
   bool ok = pectin_test_imageblock_flush(&cs_passes, &ctx, phys_wg_size, s, cs_cleanup_pass);
   lc->failed = ctx.lc.failed;
   return ok;
}
#endif

static void
apply_variant_step(void *data, struct pectin_cs_step step, uint32_t shared_bytes)
{
   struct variant_context *ctx = data;
   nir_shader *s = ctx->s;
#if 0 /* Rust drives all instruction passes and handles failures. */
   const struct variant_key *key = ctx->key;
   const struct mfcs_pipeline *p = ctx->p;
   struct lower_ctx *lc = &ctx->lc;
#endif
   switch (step.stage) {
#if 0
   case CS_PARTIAL:
      NIR_PASS(_, s, nir_shader_intrinsics_pass, lower_partial_group, nir_metadata_control_flow,
               (void *)key->whole);
      break;
#endif
   case CS_IMAGE:
      s->info.shared_size = step.image_end;
      break;
#if 0 /* Rust drives workgroup passes directly from the variant plan. */
   case CS_HOIST:
      hoist_imageblock_flushes(s, key->local);
      break;
   case CS_GUARD:
      guard_grid(s);
      break;
   case CS_COARSEN:
      if (!coarsen_workgroup(s, key->local)) {
         snprintf(lc->err, lc->err_size, "%s: workgroup coarsening failed (local %ux%ux%u)", p->name,
                  key->local[0], key->local[1], key->local[2]);
         return false;
      }
      break;
#endif
   case CS_WORKGROUP: {
      _Static_assert(sizeof(s->info.workgroup_size) == sizeof(step.physical), "Mesa workgroup size ABI");
      memcpy(s->info.workgroup_size, step.physical, sizeof(step.physical));
      break;
   }
#if 0 /* Rust resolves each original store before asking Mesa to unlink it. */
   case CS_FLUSH: {
      const uint32_t phys_wg = step.physical[0] * step.physical[1] * step.physical[2];
      return lower_imageblock_flushes(s, lc, phys_wg, p->info.imageblock_shared_base, p->info.imageblock_pixel_bytes);
   }
#endif
   case CS_PLACE: {
      s->info.shared_size = shared_bytes;
      s->info.shared_memory_explicit_layout = true;
#if 0 /* The Rust pass finishes every load before reporting an unresolved offset. */
      struct tg_place tp = { .layout = *placement };
      s->info.shared_size = tp.layout.total;
      s->info.shared_memory_explicit_layout = true;
      NIR_PASS(_, s, nir_shader_instructions_pass, place_tg_buffers, nir_metadata_control_flow, &tp);
      if (tp.left) {
         snprintf(lc->err, lc->err_size, "%s: a threadgroup buffer offset was not resolved", p->name);
         return false;
      }
#endif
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

#if 0 /* Rust advances the list from the node projection. */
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
#endif
static bool
cs_lower_variant(void *data, uint32_t forbidden)
{
   struct variant_context *ctx = data;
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
#if 0 /* Rust walks the clone immediately after this setup. */
   NIR_PASS(_, s, nir_shader_instructions_pass, lower_instr, nir_metadata_none, &ctx->lc);
   return !ctx->lc.failed;
#else
   return true;
#endif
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
   .function = cs_next_function, .access = cs_next_access, .release = ralloc_free, .index = cs_access_index,
};

static struct pectin_cs_target
cs_compile_target(void *context, bool uneven)
{
   struct variant_context *ctx = context;
   ctx->v->uneven = uneven;
   return (struct pectin_cs_target){
      .device = &g_dev, .shader = ctx->s, .output = &ctx->v->cp, .log = g_log, .mask = ctx->tex32,
#ifdef mf_compute_compile /* The NIR and partial-group fixtures capture the clone. */
      .capture = mf_compute_compile,
#endif
   };
}

#if 0 /* Rust links new cache records and publishes both successful and failed results. */
static bool
cs_report_variant(struct variant_context *ctx, bool ok)
{
   struct variant *v = ctx->v;
   struct mfcs_pipeline *p = ctx->p;
   const struct variant_key *key = ctx->key;
#if 0 /* The Rust cache transfers the clone to V3D before reporting. */
   nir_shader *s = ctx->s;
#if 0 /* Validation and divergence analysis have completed in the cache driver. */
   s->info.num_textures = v->nunits;
   s->info.num_images = 0;
   s->info.workgroup_size_variable = false;
   nir_validate_shader(s, "mfcs");
   v->uneven = cs_has_uneven_loop(p->tmpl);
#endif
   v->uneven = uneven;
#if 0 /* Recorded directly after divergence analysis. */
   mf_perf_record_setup(0, mf_perf_now_ns() - ctx->lower_start);
#endif
   v->ok = mf_compute_compile(&g_dev, s, ctx->tex32, &v->cp, g_log);
#endif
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
#if 0 /* The Rust cache starts timing before insertion. */
      ctx->lower_start = mf_perf_now_ns();
#endif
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
#if 0 /* Rust runs packing after the shared-memory size check. */
   case CS_CACHE_PACK:
      NIR_PASS(_, ctx->s, nir_shader_instructions_pass, pack_16bit_shared_io, nir_metadata_control_flow, NULL);
      break;
#endif
   case CS_CACHE_COMPILE:
      return cs_report_variant(ctx, argument != 0);
   default: abort();
   }
   return true;
}
#endif

static struct pectin_cs_entry
cs_allocate_variant(void *context)
{
   const struct variant_context *ctx = context;
   struct variant *v = calloc(1, sizeof(*v));
   if (!v)
      return (struct pectin_cs_entry){0};
   v->key = *ctx->key;
   return (struct pectin_cs_entry){v, &v->next, &v->ok, &v->cp.shared_size, &v->nunits, &v->cp.cs.qpu_count};
}

#if 0 /* Rust destroys successful pipelines before freeing their nodes. */
static bool
cs_release_step(void *context, uint8_t step, uint32_t unused)
{
   const struct variant_context *ctx = context;
   switch (step) {
   case CS_CACHE_DESTROY:
      mf_compute_destroy(&g_dev, &ctx->v->cp);
      break;
   case CS_CACHE_FREE:
      free(ctx->v);
      break;
   default: abort();
   }
   return true;
}

#endif

#if 0 /* Rust consumes the embedded program before freeing the node. */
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
#endif
static const struct pectin_cs_cache_ops cs_cache_ops = {
   .inspect = cs_inspect_variant, .allocate = cs_allocate_variant, .describe = cs_describe_variant,
   .apply = apply_variant_step, .cleanup = cs_cleanup_pass, .analysis = &cs_analysis, .passes = &cs_passes,
   .target = cs_compile_target, .open = cs_open_pass, .lower = cs_lower_variant, .log = logf_,
};

static struct pectin_cs_request
cs_request(struct variant_context *ctx, struct mfcs_pipeline *p, const struct variant_key *key,
           char *err, size_t err_size, struct variant **output)
{
#if 0 /* Rust reads the current head at lookup. */
   *ctx = (struct variant_context){.p = p, .key = key, .next = p->variants, .err = err, .err_size = err_size};
#endif
   *ctx = (struct variant_context){.p = p, .key = key, .err = err, .err_size = err_size};
   return (struct pectin_cs_request){
      .context = ctx, .current = &ctx->v, .output = output, .head = &p->variants, .count = &p->nvariants,
      .name = p->name, .error = err, .capacity = err_size, .failed = &ctx->lc.failed,
      .exact = p->exact_tex_mask, .writes = p->usage.tex_write_mask,
   };
}

#ifdef PECTIN_COMPILER_COMPARISON
static struct variant *
get_variant(struct mfcs_pipeline *p, const struct variant_key *key, char *err, size_t err_size)
{
   struct variant_context ctx;
   struct variant *output;
   const struct pectin_cs_request request = cs_request(&ctx, p, key, err, err_size, &output);
   pectin_cs_compare_variant(key, request, &cs_cache_ops);
   return output;
}
#endif

#if 0 /* Rust owns the teardown cursor. */
static void
cs_release_variants_locked(struct mfcs_pipeline *p)
{
   struct variant_context ctx = {.p = p, .next = p->variants};
   pectin_cs_retire_variants(&ctx, cs_next_variant, &g_dev, cs_variant_pipeline, cs_free_variant);
}
#endif
#if 0 /* Rust now unpacks both LOD clamps and calls Mesa directly. */
static void
decode_inline_sampler(uint64_t bits, struct sampler_key *k)
{
   *k = pectin_sampler_inline(bits, _mesa_half_to_float((uint16_t)(bits >> 24)),
                             _mesa_half_to_float((uint16_t)(bits >> 40)));
}
#endif

struct cs_shadow_ref {
   struct shadow_cache_ent *cache_ent;
   struct mf_bo *uncached_bo;
   struct mf_surface dst;
};

struct shadow_request {
   struct mfrp_pass *pass;
   struct cs_shadow_ref *compute;
#if 0 /* Rust keeps the borrowed descriptors and layout within one request. */
   const struct mfcs_texture *texture;
   const struct pectin_shadow_key *key;
   struct mf_miptree mt;
#endif
   char *err;
   size_t err_size;
};

static const struct pectin_shadow_ops shadow_ops;

#if 0 /* Rust now constructs texture views for the selected units. */
static struct pectin_job_view
job_view(const struct mfcs_texture *bt, uint32_t format)
{
   return (struct pectin_job_view){bt->handle, bt->offset, bt->pitch, bt->width, bt->height, format, bt->levels};
}
#endif

#if 0 /* Retain the previous format queries for upstream comparison. */
static uint32_t
astc_block_height(uint32_t format)
{
   return mf_format_block(format).height;
}

static uint32_t
tex_byte_span(const struct mfcs_texture *bt)
{
   const uint32_t block_height = pectin_texture_block_height(bt->pixel_format, astc_block_height);
   return pectin_pass_texture_span(bt, block_height);
}
#endif

#ifdef PECTIN_COMPILER_COMPARISON
static uint32_t
tex_byte_span(const struct mfcs_texture *bt)
{
   return pectin_pass_texture_span(bt);
}
#endif

static void rp_sampler_state(struct mf_texture_binding *tb, struct pectin_sampler_state state);

#if 0 /* Compute and render share the Rust client wrapper. */
static struct mf_bo *
wrap_bo_ex(struct mf_bo *bo, uint32_t handle, uint32_t va, uint32_t size, bool no_sync, bool no_post_sync)
{
   memset(bo, 0, sizeof(*bo));
   bo->handle = handle;
   bo->offset = va;
   bo->size = size ? size : ~0u;
   bo->no_sync = no_sync;
   bo->no_post_sync = no_post_sync;
   bo->client_mapped = handle != 0;
   return bo;
}

static struct mf_bo *
wrap_bo(struct mf_bo *bo, uint32_t handle, uint32_t va)
{
   return wrap_bo_ex(bo, handle, va, ~0u, false, false);
}
#endif

#ifdef mf_compute_run /* The partial-group fixture interprets each submitted slice. */
/* Rust owns the slice schedule. The native dispatch and its bindings stay
 * live under g_lock until this synchronous sequence of submissions ends. */
static bool
cs_submit(void *context, struct pectin_cs_slice slice, uint64_t *us)
{
   struct mf_compute_dispatch *d = context;
   d->base_x = slice.base[0];
   d->base_y = slice.base[1];
   d->base_z = slice.base[2];
   d->wg_x = slice.groups[0];
   d->wg_y = slice.groups[1];
   d->wg_z = slice.groups[2];
   d->not_first = slice.not_first;
   d->not_last = slice.not_last;
   if (!mf_compute_run(&g_dev, d))
      return false;
   *us = rp_last_job_us();
   return true;
}
#endif

struct cs_submission {
   struct mfcs_pipeline *pipeline;
   const struct mfcs_bindings *bindings;
#if 0 /* Rust retains the dispatch plan. */
   const struct pectin_cs_plan *plan;
#endif
   struct variant_context cache;
   struct variant *variants[8];
   struct mf_compute_dispatch *dispatch;
   struct mf_bo *bos;
   struct cs_shadow_ref *shadows;
   char *err;
   size_t err_size;
#if 0 /* Rust owns the submission timer. */
   uint64_t start;
#endif
};

#if 0 /* Rust updates each variant and releases the acquired shadow prefix. */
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
#ifdef mf_compute_run
      .submit = cs_submit,
#endif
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
#endif
static struct pectin_cs_selected
cs_select_box(void *context, uint32_t index)
{
   const struct cs_submission *job = context;
   struct variant *v = job->variants[index];
   job->dispatch->pipeline = &v->cp;
   return (struct pectin_cs_selected){
      .physical = cs_size(v->cp.local_size), .uneven = v->uneven,
      .estimate = &v->us_per_wg, .peak = &v->peak_us,
      .context = job->dispatch, .device = &g_dev, .last_us = rp_last_job_us,
#ifdef mf_compute_run
      .submit = cs_submit,
#endif
   };
}

#if 0 /* Rust reads the invalidation identity from the selected texture. */
static struct pectin_invalidation
cs_written(void *context, uint32_t index)
{
   const struct cs_submission *job = context;
   const struct mfcs_texture *t = &job->bindings->textures[index];
   return (struct pectin_invalidation){t->handle, t->handle ? t->surface_id : 0};
}
#endif

#if 0 /* Rust reports the failing dispatch before stopping its timer. */
static void
cs_finish_step(void *context, uint8_t step, uint32_t index, struct pectin_cs_result total)
{
   struct cs_submission *job = context;
   const struct mf_compute_dispatch *d = job->dispatch;
   const uint32_t *whole = job->plan->whole;
   switch (step) {
#if 0 /* Rust records the total time across all selected boxes. */
   case CS_BEGIN:
      job->start = mf_perf_now_ns();
      break;
#endif
   case CS_RECORD:
      if (!total.ok)
         snprintf(job->err, job->err_size,
                  "%s: CSD submit failed (kr 0x%x) in slice %u, %ux%ux%u x local %ux%ux%u, %.0f us per group",
                  job->pipeline->name, rp_last_kr(), total.slices, d->all_x, d->all_y, d->all_z,
                  whole[0], whole[1], whole[2], total.us_per_wg);
#if 0 /* Rust finishes timing after any failure text is ready. */
      mf_perf_record_csd(mf_perf_now_ns() - job->start, job->pipeline->name);
#endif
      break;
#if 0 /* Compute and render now release pins through the same Rust controller. */
   case CS_RELEASE_SHADOW:
      shadow_ref_release_locked(&job->shadows[index]);
      break;
#endif
#if 0 /* Rust owns both temporary useResource arrays. */
   case CS_FREE_BUFFERS:
      free(job->used_wraps);
      free(job->used);
      break;
#endif

#if 0 /* Rust invalidates each selected writable texture. */
   case CS_INVALIDATE: {
      const struct mfcs_texture *t = &job->bindings->textures[index];
      if (t->handle)
         shadow_cache_invalidate_locked(t->handle, t->surface_id);
      break;
   }
#endif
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
#endif
#if 0 /* Rust supplies final diagnostics directly to the log sink. */
static void
cs_finish_log(void *context, uint8_t step, uint32_t index, uint64_t us, const char *suffix)
{
   const struct cs_submission *job = context;
   const struct mf_compute_dispatch *d = job->dispatch;
   const uint32_t *whole = job->plan->whole;
   switch (step) {
   case CS_LOG_DISPATCH:
      logf_("mfcs: %s dispatched %ux%ux%u x local %ux%ux%u (%llu us)%s", job->pipeline->name, d->all_x, d->all_y, d->all_z,
            whole[0], whole[1], whole[2], (unsigned long long)us, suffix);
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
#endif
void
mfcs_log_failure(const char *what)
{
   logf_("mfcs: FAILED: %s", what);
}

#if 0 /* Rust projects pending accesses from the live descriptors. */
static struct pectin_access
cs_pending_access(void *context, uint8_t step, uint32_t index, bool read_only)
{
   const struct cs_submission *job = context;
   if (step == CS_WAIT_BUFFER) {
      const struct mfcs_buffer *b = &job->bindings->buffers[index];
      return (struct pectin_access){b->handle, b->va, 0, b->owned_bo && read_only};
   }
   const struct mfcs_texture *t = &job->bindings->textures[index];
   return (struct pectin_access){t->handle, t->va, 0, t->owned_bo && read_only};
}
#endif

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
#if 0 /* Rust initializes the parameter block and V3D descriptor together. */
   memset(g_scratch->map, 0, CS_PARAM_BYTES);
   memset(d, 0, sizeof(*d));
   d->ubo_bo[MFCS_PARAM_UBO] = g_scratch;
   d->ubo_size[MFCS_PARAM_UBO] = CS_PARAM_BYTES;
#endif
   /* The local dimensions and edge flags can differ across boxes. The
    * validated sampler, swizzle and imageblock fields are common to all. */
   const struct variant *v = job->variants[0];
   return (struct pectin_cs_resources){
#if 0 /* Rust owns the grid. */
      .words = g_scratch->map, .grid = job->plan->grid,
#endif
      .words = g_scratch->map,
      .textures = job->bindings->textures, .buffers = job->bindings->buffers,
      .samplers = v->key.smp, .swizzles = v->key.tex_swz,
      .units = v->units, .fetches = &v->fetches, .count = v->nunits,
      .written = job->pipeline->usage.buf_write_mask, .width = v->key.ib_w, .height = v->key.ib_h,
      .writes_addresses = job->pipeline->info.writes_addresses, .logging = g_log != NULL,
      .dispatch = d, .scratch = g_scratch, .wrappers = job->bos, .error = job->err, .capacity = job->err_size,
   };
}

#if 0 /* Rust now binds the client buffers, storage textures and useResource list. */
/* A setBytes slot may have no initialized client handle, and an unbound
 * slot does not supply an offset or size. */
static struct pectin_cs_buffer_input
cs_buffer(void *context, uint32_t index)
{
   const struct cs_submission *job = context;
   const struct mfcs_buffer *b = &job->bindings->buffers[index];
   const uint32_t bytes = b->bytes ? b->bytes_len : 0;
   const bool client = !bytes && b->handle;
   return (struct pectin_cs_buffer_input){bytes, client ? b->offset : 0, client ? b->size : 0, client};
}

static void
cs_bind_buffer(void *context, uint32_t index, struct pectin_cs_binding binding)
{
   const struct cs_submission *job = context;
   const struct mfcs_buffer *b = &job->bindings->buffers[index];
   struct mf_compute_dispatch *d = job->dispatch;
   struct mf_bo *bo = g_scratch;
   uint8_t *scratch = g_scratch->map;
   switch (binding.action) {
   case PECTIN_CS_TOO_LARGE:
      snprintf(job->err, job->err_size, "%s: setBytes data too large (%u bytes)", job->pipeline->name, binding.size);
      return;
   case PECTIN_CS_UNBOUND:
      snprintf(job->err, job->err_size, "%s: buffer %u is not bound", job->pipeline->name, index);
      return;
   case PECTIN_CS_CLIENT:
      bo = wrap_bo_ex(&job->bos[index], b->handle, b->va, binding.size, false, false);
      break;
   case PECTIN_CS_COPY:
      memcpy(scratch + binding.offset, b->bytes, binding.size);
      break;
   case PECTIN_CS_CLEAR:
      memset(scratch + binding.offset, 0, binding.size);
      break;
   case PECTIN_CS_REUSE:
      break;
   default: abort();
   }
   /* Constant buffers are UBOs, device buffers SSBOs. Bind both. */
   d->ubo_bo[index] = d->ssbo_bo[index] = bo;
   d->ubo_offset[index] = d->ssbo_offset[index] = binding.offset;
   d->ubo_size[index] = d->ssbo_size[index] = binding.size;
}

static void
cs_bind_storage(void *context, uint32_t index, uint32_t span)
{
   const struct cs_submission *job = context;
   const struct mfcs_texture *t = &job->bindings->textures[index];
   struct mf_compute_dispatch *d = job->dispatch;
   const uint32_t slot = MFCS_TEX_SSBO_BASE + index;
   d->ssbo_bo[slot] = wrap_bo_ex(&job->bos[MFCS_MAX_BUFFERS + index], t->handle, t->va, span,
                                  t->gpu_clean != 0, t->no_post_sync != 0);
   d->ssbo_offset[slot] = t->offset;
   d->ssbo_size[slot] = span;
}

static bool
cs_bind_used(void *context)
{
   struct cs_submission *job = context;
   const struct mfcs_bindings *bind = job->bindings;
   if (!bind->used_count)
      return true;
   job->used_wraps = calloc(bind->used_count, sizeof(*job->used_wraps));
   job->used = calloc(bind->used_count, sizeof(*job->used));
   job->dispatch->used = job->used;
   job->dispatch->used_written = job->pipeline->info.writes_addresses;
   if (!job->used_wraps || !job->used) {
      snprintf(job->err, job->err_size, "out of memory");
      return false;
   }
   for (uint32_t i = 0; i < bind->used_count; i++)
      job->used[i] = wrap_bo(&job->used_wraps[i], bind->used[i].handle, bind->used[i].va);
   job->dispatch->used_count = bind->used_count;
   return true;
}
#endif

static void
cs_bind_unit(void *context, uint32_t unit, uint32_t slot, const struct pectin_tmu_binding *binding)
{
   struct cs_submission *job = context;
#if 0 /* Rust reports the original texture slot on binding failure. */
   if (!binding) {
      const struct rp_unit *un = &job->variants[0]->units[unit];
      snprintf(job->err, job->err_size, "%s: texture %u format unsupported for TMU", job->pipeline->name, un->tex);
      return;
   }
#endif
   struct mf_texture_binding *tb = &job->dispatch->textures[unit];
   tb->surface = &job->shadows[slot].dst;
   rp_sampler_state(tb, binding->state);
}

#if 0 /* Rust publishes dispatch fields and reads only requested binding dimensions. */
static bool
cs_publish(void *context, uint64_t read_only, uint32_t units)
{
   const struct cs_submission *job = context;
   struct mf_compute_dispatch *d = job->dispatch;
   d->ssbo_readonly_mask = read_only;
   d->num_textures = units;
   d->all_x = job->plan->groups[0];
   d->all_y = job->plan->groups[1];
   d->all_z = job->plan->groups[2];
   return g_log != NULL;
}

/* Do not inspect bindings until a nonempty dispatch has a valid workgroup
 * plan. Only declared imageblocks and dynamic buffers need their storage. */
static struct pectin_cs_inputs
cs_inputs(void *context)
{
   const struct cs_submission *request = context;
   const struct mfcs_bindings *bind = request->bindings;
   const struct mf_air_info *info = &request->pipeline->info;
   _Static_assert(MFCS_MAX_TG_BUFFERS == 31 && MFCS_MAX_THREADGROUP_MEMORY == 32768u, "compute memory limits");
   struct pectin_cs_inputs in = {
      .mask = info->tg_buffer_mask, .inline_count = &info->inline_sampler_count,
      .dimensions = info->texture_dim, .bits = info->inline_sampler_bits,
      .textures = bind->textures, .samplers = bind->samplers,
   };
   if (info->imageblock_pixel_bytes || info->tile_rt_mask) {
      in.block = (struct pectin_image_block){
         bind->imageblock_width, bind->imageblock_height, info->imageblock_min_w, info->imageblock_min_h,
         info->imageblock_pixel_bytes, info->imageblock_shared_base, info->tile_rt_mask,
      };
   }
   if (in.mask) {
      in.shared = request->pipeline->tmpl->info.shared_size;
      in.bound = bind->threadgroup_length;
      in.required = info->tg_buffer_size;
   }
   return in;
}
#endif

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

#if 0 /* The lock no longer borrows a plan. Rust reads the diagnostic after unlock. */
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
#endif
static struct pectin_cs_locked
cs_lock(void *context)
{
   struct cs_submission *job = context;
   const struct mfcs_pipeline *p = job->pipeline;
   pthread_mutex_lock(&g_lock);
   /* Joint render/compute dispatch requires disjoint sets of pinned allocations. */
   const bool pending = g_kio_used && __atomic_load_n(&g_kio_used->render_pending, __ATOMIC_RELAXED);
   return (struct pectin_cs_locked){
      .usage = p->usage, .buffers = p->info.buffer_mask, .reads_addresses = p->info.reads_addresses,
      .pending = pending, .queued = pending && g_kio_used->queued_compute,
   };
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
#if 0 /* Rust owns the shadow outputs, timing records and final dispatch diagnostic. */
   struct shadow_request request = {.compute = shadows, .err = err, .err_size = err_size};
   static const struct pectin_cs_launch_ops ops = {
      .select_box = cs_select_box, .record_box = cs_record_box, .last_status = rp_last_kr, .log = cs_finish_log,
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
#endif
   const struct pectin_shadow_output output = { .compute = shadows, .error = err, .capacity = err_size };
   static const struct pectin_cs_launch_ops ops = {
      .select_box = cs_select_box, .last_status = rp_last_kr, .log = logf_,
   };
   return pectin_cs_dispatch(usage, bind, usage ? p->name : NULL, tgs, tpg, grid, &job,
                             cs_inputs, _mesa_half_to_float, cs_lock, compiler_unlock, &ops,
                             cs_begin_variant, &cs_cache_ops, &rp_pending_ops, cs_resources,
                             &output, &shadow_ops, cs_bind_unit);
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
#if 0 /* Rust now drives the base vertex pass. */
static bool
rp_lower_base_vertex(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   if (in->intrinsic != nir_intrinsic_load_base_vertex)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def_replace(&in->def, pectin_render_base_vertex(nir_alu_builder(b)));
   return true;
}

#endif

#if 0 /* Rust now drives these passes on the compiler job's NIR cursor. */
static void
rp_lower_point_size(nir_shader *vs)
{
   nir_variable *ps = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_PSIZ);
   nir_variable *pos = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_POS);
   if (!ps || !pos || !glsl_type_is_scalar(ps->type) || glsl_get_vector_elements(pos->type) != 4 ||
       glsl_get_bit_size(pos->type) != 32)
      return;
   nir_function_impl *impl = nir_shader_get_entrypoint(vs);
   nir_builder b = nir_builder_at(nir_after_impl(impl));
   const struct pectin_nir_alu alu = nir_alu_builder(&b);
   nir_def *size = nir_load_var(&b, ps);
   if (!size)
      abort();
   const unsigned bits = size->bit_size;
   if (bits != 32)
      size = nir_f2f32(&b, size);
   if (!size)
      abort();
   const struct pectin_point_size point = pectin_render_point_size(alu, size);
   nir_store_var(&b, ps, bits != 32 ? nir_f2fN(&b, point.size, bits) : point.size, 0x1);
   nir_def *position = nir_load_var(&b, pos);
   if (!position)
      abort();
   nir_store_var(&b, pos, pectin_render_point_position(alu, position, point.hidden), 0xf);
   nir_progress(true, impl, nir_metadata_control_flow);
}

static void
rp_lower_stencil(nir_shader *fs, unsigned step)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(fs);
   nir_variable *var = nir_find_variable_with_location(fs, nir_var_shader_out, FRAG_RESULT_STENCIL);
   if (step && var) {
      nir_builder b = nir_builder_at(nir_after_impl(impl));
      nir_def *value = nir_load_var(&b, var);
      if (!value)
         abort();
      nir_demote_if(&b, pectin_render_stencil_discard(nir_alu_builder(&b), value, step));
      fs->info.fs.uses_discard = true;
   }
   nir_foreach_shader_out_variable_safe(out, fs) {
      const uint8_t action = pectin_render_stencil_output(step, out == var, out->data.location == FRAG_RESULT_SAMPLE_MASK);
      if (action == RP_KEEP_OUTPUT)
         continue;
      out->data.mode = nir_var_shader_temp;
      if (action == RP_CLEAR_WRITTEN)
         fs->info.outputs_written &= ~BITFIELD64_BIT(out->data.location);
   }
   nir_progress(true, impl, nir_metadata_control_flow);
   nir_fixup_deref_modes(fs);
   NIR_PASS(_, fs, nir_lower_global_vars_to_local);
   NIR_PASS(_, fs, nir_lower_vars_to_ssa);
}

#endif

#if 0 /* Rust runs the point input visitor after fragment validation. */
static bool
rp_flip_point_coord(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   if (in->intrinsic != nir_intrinsic_load_deref)
      return false;
   const nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_in || var->data.location != VARYING_SLOT_PNTC || in->def.num_components != 2)
      return false;
   b->cursor = nir_after_instr(&in->instr);
   nir_def_rewrite_uses_after(&in->def, pectin_render_point_coord(nir_alu_builder(b), &in->def));
   return true;
}

#endif

#define RP_NUM_SMP (MFCS_MAX_SAMPLERS + MF_AIR_MAX_INLINE_SAMPLERS)
_Static_assert(MF_AIR_MAX_INLINE_SAMPLERS == 8, "render stage inline samplers");
#define RP_ZERO_BYTES (16u << 10)
#define RP_MAX_SHADOWS 32

#ifdef PECTIN_COMPILER_COMPARISON
static enum mf_format
rp_rt_format(uint32_t mtl, bool *ok)
{
   const uint8_t target = pectin_texture_target(mtl);
   *ok = target != UINT8_MAX;
   return *ok ? target : MF_FORMAT_RGBA8_UNORM;
}
#endif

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

#ifdef PECTIN_COMPILER_COMPARISON
/* The standalone TMU fixture compares each scan on its own shader. */
static inline void
rp_scan_textures(nir_shader *s, uint32_t *tex_mask, uint32_t *smp_mask)
{
   const struct pectin_texture_usage usage = pectin_texture_scan(s, next_texture, false, 0);
   *tex_mask |= usage.textures;
   *smp_mask |= usage.samplers;
}

static inline void
rp_scan_tmu(nir_shader *s, unsigned units, uint32_t *tex_ok, uint32_t *smp_ok, uint32_t tex_smp[MFCS_MAX_TEXTURES])
{
   const struct pectin_texture_usage usage = pectin_texture_scan(s, next_texture, true, units);
   *tex_ok = usage.tmu_textures;
   *smp_ok = usage.tmu_samplers;
   memcpy(tex_smp, usage.pairs, sizeof(usage.pairs));
}
#endif

uint32_t
mfcs_pipeline_unsampled_textures(const struct mfcs_pipeline *p)
{
#if 0 /* Scan the template and apply its read mask together. */
   const struct pectin_texture_usage usage = pectin_texture_scan(p->tmpl, walk_textures, true, MF_CS_MAX_TEXTURES);
   return pectin_texture_unsampled(p->usage.tex_read_mask, usage.tmu_textures);
#else
   return pectin_compute_unsampled(p->tmpl, next_texture, p->usage.tex_read_mask);
#endif
}

/* Applications and WindowServer keep many specialized PSOs. Retain their
 * immutable translation in Mesa's compact form between variant builds.
 * Pack before publishing RP_X_DONE. Each compiler gets a private reader. */
#if 0 /* Rust owns the template sequence and cache status. */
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
#endif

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
#if 0 /* Rust selects the translated stage and copies the requested resource. */
   return arg_resource(stage ? &p->fs.info : &p->vs.info, i, out);
#endif
   return pectin_render_arg_resource(&p->vs.info, &p->fs.info, stage, i, out);
}

#if 0 /* Rust drains pending work and releases the final key before freeing the pipeline. */
static void
rp_destroy_locked(struct mfrp_pipeline *p)
{
   if (p->variants) rp_drain_locked();
   for (struct rp_variant *v = p->variants, *n; v; v = n) {
      n = v->next;
      if (v->ok)
         mf_pipeline_destroy(&g_dev, &v->rp);
      free(v);
   }
   ralloc_free(p->vs.tmpl);
   ralloc_free(p->fs.tmpl);
   blob_finish(&p->vs.packed);
   blob_finish(&p->fs.packed);
   free(p->ddesc);
   pectin_release_key(p->share_key);
   pthread_cond_destroy(&p->cond);
   pthread_mutex_destroy(&p->lock);
   free(p);
}
#endif

static const struct pectin_lifetime_ops rp_lifetime_ops;

static struct rp_variant *
rp_lock_device(struct mfrp_pipeline *p)
{
   pthread_mutex_lock(&g_lock);
   return p->variants;
}

#if 0 /* Rust releases each retired variant through the shared V3D backend. */
static struct rp_variant *
rp_drop_variant(struct rp_variant *v)
{
   struct rp_variant *next = v->next;
   if (v->ok)
      mf_pipeline_destroy(&g_dev, &v->rp);
   free(v);
   return next;
}
#endif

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

#if 0 /* Workers, cancellation and creators now share the Rust release path. */
/* drops a reference; the last one frees the pipeline */
static void
rp_unref(struct mfrp_pipeline *p)
{
   pthread_mutex_lock(&p->lock);
   p->refs = pectin_pipeline_refs(p->refs, RP_REF_RELEASE);
   const bool last = p->refs.total == 0;
   pthread_mutex_unlock(&p->lock);
   if (!last)
      return;
   pthread_mutex_lock(&g_lock);
   rp_destroy_locked(p);
   pthread_mutex_unlock(&g_lock);
}
#endif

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

#if 0 /* The translator packs the selected rows directly. */
static const struct mf_air_constants *
rp_constants(const struct mfcs_constants *in, struct mf_air_constants *out)
{
   return in && pectin_pack_constants(in->set, in->bytes, true, out) ? out : NULL;
}
#endif

/* deferred pipelines with the same description (mfrp_pipeline_desc.defer_translation) */
static pthread_mutex_t g_rp_share_lock = PTHREAD_MUTEX_INITIALIZER;
static struct mfrp_pipeline *g_rp_share;
/* Counters exposed by mfrp_debug_counts. */
static uint64_t g_rp_ntranslations, g_rp_ncompiles;
#if 0 /* The Rust scheduler owns the per-process compile thread limit. */
static unsigned g_rp_thread_limit;
#endif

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

#if 0 /* Rust owns the template sequence and cache status. */
struct rp_templates {
   struct mfrp_pipeline *pipeline;
   struct mf_air_varyings *vary;
   const struct rp_disk_pair *pair;
};
#endif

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

#if 0 /* Rust owns the template sequence and cache status. */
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

#if 0 /* Rust retains the cache allocation through copy, clone and any reset. */
static bool
rp_disk_read(struct mfrp_pipeline *p, const uint8_t digest[32], struct mf_air_varyings *vary)
{
   size_t n = 0;
   struct rp_disk_pair *pair = mf_air_cache_read(&g_dev, digest, &n);
   if (!pair)
      return false;
   struct rp_templates ctx = {p, vary, pair};
   const bool ok = n > sizeof(*pair) &&
      pectin_restore_templates(pair->header, n - sizeof(*pair), pair->vs.stage, pair->fs.stage,
                               &ctx, rp_restore_template);
   free(pair);
   return ok;
}
#endif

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

#if 0 /* Rust submits the serialized pair directly to the V3D cache. */
static void
rp_disk_write(struct mfrp_pipeline *p, struct pectin_template_header header)
#else
static struct rp_serialized
rp_serialize_pair(struct mfrp_pipeline *p, struct pectin_template_header header)
#endif
{
   struct rp_disk_pair pair;
#if 0 /* Rust has checked the serialized lengths and supplied the header. */
   if (!pectin_template_header(p->vs.packed.size, p->fs.packed.size, count, &pair.header))
      return;
#endif
   pair.header = header;
   /* Preserve the initialized object representations, including internal padding. */
   memcpy(&pair.vs, &p->vs.info, sizeof(pair.vs));
   memcpy(&pair.fs, &p->fs.info, sizeof(pair.fs));
   struct blob data;
   blob_init(&data);
   blob_write_bytes(&data, &pair, sizeof(pair));
   blob_write_bytes(&data, p->vs.packed.data, pair.header.vs_size);
   blob_write_bytes(&data, p->fs.packed.data, pair.header.fs_size);
#if 0 /* The Rust owner releases the dynamic blob after submission. */
   if (!data.out_of_memory)
      mf_air_cache_write(&g_dev, p->digest, data.data, data.size);
   blob_finish(&data);
#else
   if (data.out_of_memory) {
      blob_finish(&data);
      return (struct rp_serialized){0};
   }
   /* blob_init uses realloc storage. Transfer it without an extra trim. */
   return (struct rp_serialized){data.data, data.size};
#endif
}
#endif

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

#include "../../crates/graphics-compiler/native/template_pass.h"

#if 0 /* Rust selects the position output and clip vector before input validation. */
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
#endif

#if 0 /* Rust validates both stage resource counts and address flags. */
static bool
rp_indirect_resources(const struct mfrp_pipeline *p)
{
   return p->vs.info.arg_resource_count || p->fs.info.arg_resource_count ||
          p->vs.info.reads_addresses || p->fs.info.reads_addresses;
}
#endif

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
   const char *name;
};
_Static_assert(sizeof(struct rp_validation) == 48 && _Alignof(struct rp_validation) == 8 &&
               offsetof(struct rp_validation, stages) == 0 && offsetof(struct rp_validation, samples) == 20 &&
               offsetof(struct rp_validation, arguments) == 24 && offsetof(struct rp_validation, addresses) == 32 &&
               offsetof(struct rp_validation, name) == 40, "pipeline validation");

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
      .addresses = {p->vs.info.reads_addresses, p->fs.info.reads_addresses}, .name = p->name,
   };
}

#if 0 /* Rust formats input failures from the retained pipeline and descriptor. */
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
#endif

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
#if 0 /* Rust includes any prior masks in the scan result. */
   p->vs.tex_mask |= vs->textures;
   p->vs.smp_mask |= vs->samplers;
   p->fs.tex_mask |= fs->textures;
   p->fs.smp_mask |= fs->samplers;
#else
   p->vs.tex_mask = vs->textures;
   p->vs.smp_mask = vs->samplers;
   p->fs.tex_mask = fs->textures;
   p->fs.smp_mask = fs->samplers;
#endif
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

#if 0 /* Rust checks the stage pair, times translation and handles packing failures. */
static bool
rp_translate_step(struct rp_translate_context *ctx, uint8_t step)
{
   struct mfrp_pipeline *p = ctx->pipeline;
#if 0 /* Used by the retained native cache and translation steps. */
   const struct mfrp_pipeline_desc *d = ctx->desc;
#endif
   switch (step) {
#if 0 /* The Rust translator computes the key and validates cached records. */
   case RP_TEMPLATE_DISK_KEY:
      p->cacheable = rp_disk_key(d, p->digest);
      return p->cacheable;
   case RP_TEMPLATE_READ:
      return rp_disk_read(p, p->digest, &ctx->vary);
#endif
   case RP_TEMPLATE_HIT:
      logf_("mfrp: AIR disk hit %s", p->name);
      return true;
   case RP_TEMPLATE_LOCK:
      pthread_mutex_lock(&g_front_lock);
      return true;
#if 0 /* Rust shares the varying table across both AIR translations. */
   case RP_TEMPLATE_VERTEX:
      p->vs.tmpl = mf_air_to_nir_linked(&g_dev, d->vs_bitcode, d->vs_size, d->vs_name, ctx->vs_fc,
                                        (const struct mf_air_linked_function *)d->vs_linked, d->vs_linked_count, false,
                                        &ctx->vary, &p->vs.info, ctx->err, ctx->err_size);
      return p->vs.tmpl != NULL;
   case RP_TEMPLATE_FRAGMENT:
      p->fs.tmpl = mf_air_to_nir_linked(&g_dev, d->fs_bitcode, d->fs_size, d->fs_name, ctx->fs_fc,
                                        (const struct mf_air_linked_function *)d->fs_linked, d->fs_linked_count, false,
                                        &ctx->vary, &p->fs.info, ctx->err, ctx->err_size);
      return p->fs.tmpl != NULL;
#endif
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
#if 0 /* Rust runs the position edit immediately after setting this flag. */
      if (p->vertex_only)
         rp_outside_view(p->vs.tmpl);
#endif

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
#if 0 /* Rust owns the template sequence and cache status. */
   case RP_TEMPLATE_PACK_VS: return rp_pack_template(&p->vs);
   case RP_TEMPLATE_PACK_FS: return rp_pack_template(&p->fs);
#endif

#if 0 /* Rust supplies the validated cache header to rp_disk_write. */
   case RP_TEMPLATE_STORE:
      rp_disk_write(p, p->digest, ctx->vary.count);
      return true;
#endif
   case RP_TEMPLATE_PACK_FAILED:
      snprintf(ctx->err, ctx->err_size, "out of memory storing translated shader");
      return true;
   default: return false;
   }
}

#if 0 /* Both creation and the worker call the Rust translator directly. */
static bool
rp_translate(struct mfrp_pipeline *p, const struct mfrp_pipeline_desc *d, char *err, size_t err_size)
{
   __atomic_fetch_add(&g_rp_ntranslations, 1, __ATOMIC_RELAXED);
   struct mf_air_constants fcs[2];
   struct rp_translate_context ctx = { .pipeline = p, .desc = d, .err = err, .err_size = err_size };
   ctx.vs_fc = rp_constants(d->vs_constants, &fcs[0]);
   ctx.fs_fc = rp_constants(d->fs_constants, &fcs[1]);
   ctx.start = rp_now_us();
   p->cacheable = false;
   return pectin_render_translate(d, &ctx, rp_translate_step);
}
#endif

static uint64_t
rp_translation_start(struct mfrp_pipeline *p)
{
   const uint64_t start = rp_now_us();
   p->cacheable = false;
   return start;
}
#endif

static const struct pectin_creation_ops rp_creation_ops;

#if 0 /* Rust owns descriptor preparation, validation and creation. */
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
#if 0 /* The Rust creation sequence now supplies this plan directly. */
      const struct pectin_color_plan colors =
         pectin_render_colors(d->color, d->fs_bitcode != NULL, samples->msaa, p->ms.alpha_to_one);
#endif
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
#if 0 /* Rust owns lookup and publication for deferred pipelines. */
   case RP_CREATE_DEFER:
      ctx->pipeline = rp_deferred_create(p, d, err, err_size);
      return ctx->pipeline != NULL;
   case RP_CREATE_TRANSLATE:
      return rp_translate(p, d, err, err_size);
#endif
   case RP_CREATE_DESTROY:
      logf_("mfrp: pipeline %s refused: %s", p->name, err);
#if 0 /* Rust destroys the unpublished pipeline after this diagnostic. */
      pthread_mutex_lock(&g_lock);
      rp_destroy_locked(p);
      pthread_mutex_unlock(&g_lock);
#endif
      return true;
   default: return false;
   }
}

#endif

struct mfrp_pipeline *
mfrp_pipeline_create(const struct mfrp_pipeline_desc *d, char *err, size_t err_size)
{
#if 0 /* Rust rejects an unavailable backend before reading the descriptor. */
   err[0] = 0;
   if (!g_ok) {
      snprintf(err, err_size, "GPU back end not initialised");
      return NULL;
   }
   return pectin_render_create(d, err, err_size, &rp_creation_ops);
#endif
   return pectin_render_create(g_ok, d, err, err_size, &rp_creation_ops);
}

#if 0 /* Rust drops the creator claim under the registry lock before final release. */
void
mfrp_pipeline_destroy(struct mfrp_pipeline *p)
{
   if (!p)
      return;
   const bool shared = p->share_key.b != NULL;
   if (shared)
      pthread_mutex_lock(&g_rp_share_lock);
   pthread_mutex_lock(&p->lock);
   p->refs = pectin_pipeline_refs(p->refs, RP_REF_CLOSE);
   const bool last = p->refs.destroyed;
   pthread_mutex_unlock(&p->lock);
   if (shared) {
      if (last) {
         for (struct mfrp_pipeline **pp = &g_rp_share; *pp; pp = &(*pp)->share_next)
            if (*pp == p) {
               *pp = p->share_next;
               break;
            }
      }
      pthread_mutex_unlock(&g_rp_share_lock);
   }
   rp_unref(p);
}
#endif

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

#if 0 /* The Rust registry owner unlinks the final creator under this lock. */
static void
rp_unlink_pipeline(struct mfrp_pipeline *p)
{
   for (struct mfrp_pipeline **pp = &g_rp_share; *pp; pp = &(*pp)->share_next) {
      if (*pp == p) {
         *pp = p->share_next;
         break;
      }
   }
}
#endif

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

#if 0 /* Rust selects complete constants and emits partially known loads lane by lane. */
/* Loads from the configuration in fragment buffer 0 become its values. */
static bool
rp_config_instr(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   const struct rp_fragment *ctx = data;
   struct pectin_fragment_load load;
   nir_const_value v[NIR_MAX_VEC_COMPONENTS];
   if (!rp_fragment_load(in, &load) ||
       !pectin_fragment_config(load, ctx->key->fs_config, ctx->key->fs_config_size, v))
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def_replace(&in->def, nir_build_imm(b, load.components, load.bits, v));
   return true;
}

/* Loads of known values become these values. */
static bool
rp_values_instr(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   const struct rp_fragment *ctx = data;
   struct pectin_fragment_load load;
   uint8_t values[NIR_MAX_VEC_COMPONENTS];
   if (!rp_fragment_load(in, &load) ||
       !pectin_fragment_values(load, ctx->p->field, ctx->p->nfields, ctx->key->fs_values, values))
      return false;
   const unsigned n = load.components, bits = load.bits;
   b->cursor = nir_before_instr(&in->instr);
   nir_def *v[NIR_MAX_VEC_COMPONENTS];
   for (unsigned c = 0; c < n; c++) {
      const enum rp_value x = values[c];
      if (x == RP_ANY)
         v[c] = nir_load_ubo(b, 1, bits, in->src[0].ssa, nir_iadd_imm(b, in->src[1].ssa, c * (bits / 8)),
                             .access = nir_intrinsic_access(in), .align_mul = bits / 8, .align_offset = 0,
                             .range_base = nir_intrinsic_range_base(in), .range = nir_intrinsic_range(in));
      else
         v[c] = x == RP_ONE_FLOAT ? nir_imm_floatN_t(b, 1.0, bits) : nir_imm_intN_t(b, x == RP_ONE_INT, bits);
   }
   nir_def_replace(&in->def, nir_vec(b, v, n));
   return true;
}

#endif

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

#if 0 /* Rust owns the template sequence and cache status. */
static struct rp_serialized
rp_packed_fragment(void *data)
{
   const struct rp_fragment *ctx = data;
   return (struct rp_serialized){ctx->stage.packed.data, ctx->stage.packed.size};
}
#endif

static struct rp_template_stage
rp_fragment_stage(void *data)
{
   struct rp_fragment *ctx = data;
   return (struct rp_template_stage){&ctx->stage, &ctx->stage.packed};
}

static bool
rp_fragment_step(void *data, uint8_t step)
{
   struct rp_fragment *ctx = data;
   struct rp_stage *stage = &ctx->stage;
   nir_shader *s = stage->tmpl;
   bool progress = false;
   switch (step) {
#if 0 /* Rust retains the cache allocation through Mesa deserialization. */
   case RP_FS_READ: {
      struct mesa_blake3 h;
      _mesa_blake3_init(&h);
      _mesa_blake3_update(&h, "configuration", 13);
      _mesa_blake3_update(&h, ctx->p->digest, sizeof(ctx->p->digest));
      _mesa_blake3_update(&h, ctx->key->fs_config, ctx->key->fs_config_size);
      _mesa_blake3_final(&h, ctx->digest);
      size_t n = 0;
      void *bytes = mf_air_cache_read(&g_dev, ctx->digest, &n);
      if (!bytes)
         return false;
      struct blob_reader reader;
      blob_reader_init(&reader, bytes, n);
      stage->tmpl = nir_deserialize(NULL, ctx->p->fs.options, &reader);
      free(bytes);
      return true;
   }
#endif
   case RP_FS_CLONE:
      stage->tmpl = rp_clone_template(&ctx->p->fs);
      NIR_PASS(_, stage->tmpl, nir_lower_returns);
      break;
#if 0 /* The Rust visitor reports progress to the folding loop. */
   case RP_FS_CONFIG:
      NIR_PASS(progress, s, nir_shader_intrinsics_pass, rp_config_instr, nir_metadata_control_flow, ctx);
      break;
   case RP_FS_VALUES:
      NIR_PASS(progress, s, nir_shader_intrinsics_pass, rp_values_instr, nir_metadata_control_flow, ctx);
      break;
#endif
   case RP_FS_CONSTANT_FOLDING: NIR_PASS(progress, s, nir_opt_constant_folding); break;
   case RP_FS_DEAD_CF: NIR_PASS(progress, s, nir_opt_dead_cf); break;
   case RP_FS_REMOVE_PHIS: NIR_PASS(progress, s, nir_opt_remove_phis); break;
   case RP_FS_COPY_PROP: NIR_PASS(progress, s, nir_opt_copy_prop); break;
   case RP_FS_DCE: NIR_PASS(progress, s, nir_opt_dce); break;
   case RP_FS_ALGEBRAIC: NIR_PASS(progress, s, nir_opt_algebraic); break;
   case RP_FS_CSE: NIR_PASS(progress, s, nir_opt_cse); break;
#if 0 /* The fragment and stage pair now share the Rust template driver. */
   case RP_FS_PACK:
      return rp_pack_template(stage);
   case RP_FS_STORE:
#if 0 /* Rust writes the borrowed blob before cloning. */
      mf_air_cache_write(&g_dev, ctx->digest, stage->packed.data, stage->packed.size);
#endif
      stage->tmpl = rp_clone_template(stage);
      break;
   case RP_FS_FINISH:
      blob_finish(&stage->packed);
      break;
#endif

   }
   return progress;
}

#ifndef RP_LARGE_FUNCTION
#define RP_LARGE_FUNCTION 250   /* LLVM instructions */
#endif

#if 0 /* The translator reads constant loads directly from the private clone. */
/* Notes the places in its buffers that a large fragment function reads at fixed addresses. */
static void
rp_find_fields(struct mfrp_pipeline *p)
{
   struct rp_fragment ctx = { .p = p };
   if (!pectin_fragment_fields(p->fs.info.instructions, RP_LARGE_FUNCTION, &ctx, rp_fragment_step))
      return;
   nir_shader *s = ctx.stage.tmpl;
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            struct pectin_fragment_load load;
            if (instr->type == nir_instr_type_intrinsic && rp_fragment_load(nir_instr_as_intrinsic(instr), &load))
               pectin_render_record(p->field, &p->nfields, load.buffer, load.offset, load.bits / 8, load.components);
         }
      }
   }
   ralloc_free(s);
}
#endif

#if 0 /* The configuration fixture now uses the same cache operations as compilation. */
/* The fragment shader of p for the configuration in key. The result is kept on disk. The compiled programs are
 * found by the shader they were made from, so without it a known program would still need the whole template. */
static nir_shader *
rp_fragment_shader(const struct mfrp_pipeline *p, const struct rp_key *key)
{
   struct rp_fragment ctx = { .p = p, .key = key };
   pectin_fragment_shader(p->cacheable, key->fs_config_size, key->fs_values, &ctx, rp_fragment_step);
   return ctx.stage.tmpl;
}
#endif

#if 0 /* Rust remaps fragment buffer loads while installing the private clone. */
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
#if 0 /* Rust supplies the entire table once per clone. */
            const uint32_t ubo = pectin_fragment_ubo(idx);
#else
            if (idx >= MFCS_MAX_BUFFERS)
               continue;
            const uint32_t ubo = remap[idx];
#endif
            if (ubo == idx)
               continue;
            b.cursor = nir_before_instr(instr);
            nir_src_rewrite(&in->src[0], nir_imm_int(&b, (int)ubo));
         }
      }
      nir_progress(true, impl, nir_metadata_control_flow);
   }
}
#endif

#if 0 /* Rust owns the coordinate and predicted vertex worker entries. */
/* coordinate shader compiled on a thread of its own, alongside the FS */
struct rp_cs_job {
   nir_shader *vs_bin;
   struct mf_shader cs;
   bool ok;
   uint64_t us;
};

static void *
rp_cs_thread(void *data)
{
   struct rp_cs_job *j = data;
   const uint64_t t0 = rp_now_us();
   j->ok = mf_pipeline_compile_cs(&g_dev, j->vs_bin, &j->cs, g_log);
   j->us = rp_now_us() - t0;
   return NULL;
}

/* render VS compiled on a thread of its own alongside the FS, against the FS
 * input slots worked out before the FS compile (mf_pipeline_compile_fs_targets_cb) */
struct rp_vs_job {
   struct mfrp_pipeline *p;
   const struct rp_variant *v;
   const nir_shader *vs; /* prepared VS, cloned */
   nir_shader *clone;
   struct mf_fs_inputs in;
   pthread_t t;
   bool started;
   bool ok;
   struct mf_shader out;
   uint64_t us;
};

static void *
rp_vs_thread(void *data)
{
   struct rp_vs_job *j = data;
   const uint64_t t0 = rp_now_us();
   j->ok = mf_vs_compile_for_inputs(&g_dev, j->clone, &j->in, &j->out, g_log);
   j->clone = NULL;
   j->us = rp_now_us() - t0;
   return NULL;
}
#endif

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

#if 0 /* Retain the native lookup and input callback from ee579de for upstream comparison. */
/* The borrowable vertex stage of another compiled variant of p whose FS reads
 * the given varyings (in), or NULL. */
static const struct rp_variant *
rp_vs_lender(struct mfrp_pipeline *p, const struct rp_variant *v, const struct mf_render_pipeline *fs_only,
             const struct mf_fs_inputs *in)
{
   const struct rp_variant *lender = NULL;
   pthread_mutex_lock(&p->lock);
   for (const struct rp_variant *o = p->variants; o && !lender; o = o->next)
      if (o != v && o->state == RP_V_DONE && o->ok && !o->key.layer_prim && !v->key.layer_prim &&
          o->key.points == v->key.points &&
          !memcmp(&o->key.vertex, &v->key.vertex, sizeof(v->key.vertex)) &&
          (fs_only ? mf_pipeline_vs_compatible(&o->rp, fs_only)
                   : (o->rp.vs.prog_data && !o->rp.vs_borrowed && mf_pipeline_fs_inputs_equal(&o->rp, in))))
         lender = o;
   pthread_mutex_unlock(&p->lock);
   return lender;
}

/* Called on the FS compiling thread once its input slots are known: start the
 * render VS unless another variant's vertex stage will be borrowed. */
static void
rp_fs_inputs_known(void *ctx, const struct mf_fs_inputs *in)
{
   struct rp_vs_job *j = ctx;
   /* MFRP_VS_ALONGSIDE=0: compile the VS after the FS (for measurements) */
   if (getenv("MFRP_VS_ALONGSIDE") && atoi(getenv("MFRP_VS_ALONGSIDE")) == 0)
      return;
   if (!in->valid || rp_vs_lender(j->p, j->v, NULL, in))
      return;
   j->in = *in;
   j->clone = nir_shader_clone(NULL, j->vs);
   if (!rp_thread_start(&j->t, rp_vs_thread, j, false)) {
      ralloc_free(j->clone);
      j->clone = NULL;
      return;
   }
   j->started = true;
}
#endif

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
#if 0 /* Rust reads the parallel vertex compilation setting. */
   case RP_PREDICT_ENABLED: {
      const char *alongside = getenv("MFRP_VS_ALONGSIDE");
      return !alongside || atoi(alongside) != 0;
   }
#endif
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
#ifdef PECTIN_COMPILER_COMPARISON
struct rp_xr_lower {
   nir_variable *packed;
   unsigned mask;
   bool invalid;
};

#endif

#if 0 /* Rust visits all color operations even after an invalid output. */
static bool
rp_xr_instr(nir_builder *b, nir_intrinsic_instr *in, void *arg)
{
   struct rp_xr_lower *x = arg;
   if (in->intrinsic == nir_intrinsic_load_tlb_color_brcm) {
      if (!nir_src_is_const(in->src[0]) || nir_src_as_uint(in->src[0]) != 0)
         return false;
      b->cursor = nir_before_instr(&in->instr);
      nir_def *v = pectin_render_xr_load(nir_alu_builder(b), nir_intrinsic_component(in));
      nir_def_rewrite_uses(&in->def, v);
      nir_instr_remove(&in->instr);
      return true;
   }
   if (in->intrinsic != nir_intrinsic_store_deref)
      return false;
   nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_out || var->data.location != FRAG_RESULT_DATA0)
      return false;
   nir_def *rgba = in->src[1].ssa;
   if (!pectin_render_xr_valid_store(glsl_get_base_type(var->type) == GLSL_TYPE_FLOAT, rgba->num_components,
                                    rgba->bit_size, nir_intrinsic_write_mask(in))) {
      x->invalid = true;
      return false;
   }
   b->cursor = nir_before_instr(&in->instr);
   if (!x->packed) {
      x->packed = nir_variable_create(b->shader, nir_var_shader_out, glsl_uint_type(), "xr_word");
      x->packed->data.location = FRAG_RESULT_DATA0;
   }
   nir_def *word = pectin_render_xr_store(nir_alu_builder(b), rgba, x->mask);
   nir_store_var(b, x->packed, word, 1);
   nir_instr_remove(&in->instr);
   return true;
}

#endif

#include "../../crates/graphics-compiler/native/render_pass.h"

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
#if 0 /* The attribute pass now retains these fields only in Rust. */
   nir_variable *point_size, *position, *stencil;
   unsigned point_bits;
#endif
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

#if 0 /* The active attribute adapter below lends output variables directly to Rust. */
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
#endif

#include "../../crates/graphics-compiler/native/attribute_pass.h"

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

#include "../../crates/graphics-compiler/native/fragment_pass.h"

static void
rp_release_fields(void *context)
{
   struct rp_fragment *ctx = context;
   ralloc_free(ctx->stage.tmpl);
}

struct pectin_fragment_ops {
   struct rp_fragment_source (*begin)(void *, struct mfrp_pipeline *, const struct rp_variant *);
   bool (*apply)(void *, uint8_t);
   nir_intrinsic_instr *(*next)(void *, struct pectin_fragment_load *, uint32_t *);
   void (*release)(void *);
   void (*rewrite)(void *, nir_intrinsic_instr *, uint32_t);
   struct rp_air_cache (*digest)(void *);
   void (*deserialize)(void *, const uint8_t *, size_t);
   struct rp_template_stage (*stage)(void *);
   void (*open)(void *, uint8_t, struct pectin_nir_pass *);
   const struct rp_template_storage *storage;
};

_Static_assert(sizeof(struct pectin_fragment_ops) == 80 && _Alignof(struct pectin_fragment_ops) == 8 &&
               offsetof(struct pectin_fragment_ops, begin) == 0 && offsetof(struct pectin_fragment_ops, apply) == 8 &&
               offsetof(struct pectin_fragment_ops, next) == 16 && offsetof(struct pectin_fragment_ops, release) == 24 &&
               offsetof(struct pectin_fragment_ops, rewrite) == 32 && offsetof(struct pectin_fragment_ops, digest) == 40 &&
               offsetof(struct pectin_fragment_ops, deserialize) == 48 && offsetof(struct pectin_fragment_ops, stage) == 56 &&
               offsetof(struct pectin_fragment_ops, open) == 64 && offsetof(struct pectin_fragment_ops, storage) == 72,
               "pectin_fragment_ops");

static const struct pectin_fragment_ops rp_fragment_ops = {
   .begin = rp_begin_fragment, .apply = rp_fragment_step, .next = rp_next_fragment_load,
   .release = rp_release_fields, .rewrite = rp_rewrite_buffer,
   .open = rp_open_fragment, .digest = rp_configuration_digest, .deserialize = rp_deserialize_fragment,
   .stage = rp_fragment_stage, .storage = &rp_template_storage_ops,
};

#ifdef PECTIN_COMPILER_COMPARISON
void pectin_specialize_fragment(const struct pectin_fragment_ops *, void *, const struct rp_key *, bool,
                                const struct rp_field (*)[RP_MAX_FIELDS], uint32_t);

static nir_shader *
rp_fragment_shader(const struct mfrp_pipeline *p, const struct rp_key *key)
{
   struct rp_fragment ctx = { .p = p, .key = key };
   pectin_specialize_fragment(&rp_fragment_ops, &ctx, key, p->cacheable, &p->field, p->nfields);
   return ctx.stage.tmpl;
}
#endif

#if 0 /* Rust finishes or discards the joined stages directly. */
static bool
rp_vertex_step(void *context, uint8_t step, const struct rp_variant *lender)
{
   struct rp_compile_job *job = context;
   struct rp_variant *v = job->v;
   struct mf_shader *cs = &job->coordinate.cs, *vs = &job->vertex.out;
   switch (step) {
#if 0 /* The Rust compiler checks its own prediction after both joins. */
   case RP_VS_INPUTS_MATCH: return mf_pipeline_fs_inputs_equal(&v->rp, &job->vertex.in);
#endif
   case RP_VS_DROP_VERTEX: mf_shader_destroy(&g_dev, vs); break;
   case RP_VS_REPORT_MISMATCH:
      logf_("mfrp: %s variant #%u: FS inputs differ from the predicted ones, VS compiled again",
            job->p->name, v->serial);
      break;
   case RP_VS_DROP_COORDINATE: mf_shader_destroy(&g_dev, cs); break;
   case RP_VS_FREE_SOURCE: ralloc_free(job->vs); break;
   case RP_VS_DROP_PIPELINE: mf_pipeline_destroy(&g_dev, &v->rp); break;
   case RP_VS_START_TIMER: job->start = rp_now_us(); break;
   case RP_VS_BORROW: return mf_pipeline_borrow_vs(&g_dev, &v->rp, &lender->rp, g_log);
   case RP_VS_FINISH: return mf_pipeline_finish_vertex(&g_dev, cs, vs, &v->rp, g_log);
   case RP_VS_COMPILE: return mf_pipeline_compile_vs_with_cs(&g_dev, job->vs, cs, &v->rp, g_log);
   default: return false;
   }
   return true;
}
#endif

static void
rp_vertex_prepared(void *storage)
{
   struct rp_compile_job *job = storage;
   job->ms = job->p->ms;
   job->ms.points = job->v->key.points;
   job->ms.clip_distances = job->vs->info.clip_distance_array_size;
}

#if 0 /* Rust diagnoses a failed vertex prediction after joining both workers. */
static void
rp_vertex_mismatch(void *storage)
{
   const struct rp_compile_job *job = storage;
   logf_("mfrp: %s variant #%u: FS inputs differ from the predicted ones, VS compiled again",
         job->p->name, job->v->serial);
}
#endif

static struct pectin_vertex_target
rp_vertex_target(void *storage)
{
   struct rp_compile_job *job = storage;
   return (struct pectin_vertex_target){
      .stages = {&g_dev, &job->vs, &job->coordinate.cs, &job->vertex.out, &job->v->rp, g_log},
      .coordinate = &job->coordinate.work, .prepared = rp_vertex_prepared,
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
rp_compile_step(void *context, uint8_t step)
{
   struct rp_compile_job *job = context;
   struct mfrp_pipeline *p = job->p;
#if 0 /* The active texture pass borrows the key in rp_open_pass. */
   struct rp_variant *v = job->v;
   const struct rp_key *key = &v->key;
#endif
   switch (step) {
#if 0 /* Rust drives specialization and remapping before XR lowering. */
   case RP_CLONE_FS:
      job->fs = rp_fragment_shader(p, key);
      rp_remap_fs_buffers(job->fs);
      break;
#endif
#if 0 /* Rust keeps XR output state through the pass. */
   case RP_PACK_XR: {
      struct rp_xr_lower x = { .mask = p->color[0].write_mask };
      NIR_PASS(_, job->fs, nir_shader_intrinsics_pass, rp_xr_instr, nir_metadata_control_flow, &x);
      job->packed = x.packed != NULL;
      return !x.invalid;
   }
   case RP_XR_PACKED: return job->packed;
#endif
#if 0 /* Rust now drives these attribute passes. */
   case RP_CLEAN_XR:
      NIR_PASS(_, job->fs, nir_opt_dce);
      NIR_PASS(_, job->fs, nir_remove_dead_variables, nir_var_shader_out, NULL);
      break;
#endif
#if 0 /* Rust walks this stage's texture pass before validation. */
   case RP_LOWER_FS: {
      struct lower_ctx lf = {
         .tex_fmt = key->fs_tex, .tex_swz = key->fs_swz, .smp = key->fs_smp, .ubo = true, .unbound_zero = true,
         .units = v->units, .nunits = &v->nunits, .tex32 = &v->tex32, .mip_used = &v->mip_used, .mip_slot_base = 0,
         .tmu_forbidden_mask = key->raster_fragment_mask, .tex_mem_base = RP_UBO_FS_TEX,
         .tex_param_base = MFCS_MAX_TEXTURES, .err = v->err, .err_size = sizeof(v->err),
      };
      NIR_PASS(_, job->fs, nir_shader_instructions_pass, lower_instr, nir_metadata_none, &lf);
      return !lf.failed;
   }
#endif
   case RP_VALIDATE_FS:
      job->fs->info.num_textures = 0;
      job->fs->info.num_images = 0;
      nir_validate_shader(job->fs, "mfrp fs");
      break;
#if 0 /* Rust drives the attribute passes directly. */
   case RP_LOWER_STENCIL: rp_lower_stencil(job->fs, key->stencil_step); break;
#endif
#if 0 /* Rust flips point coordinates when the selected variant requires it. */
   case RP_FLIP_POINTS:
      NIR_PASS(_, job->fs, nir_shader_intrinsics_pass, rp_flip_point_coord, nir_metadata_control_flow, NULL);
      break;
#endif
   case RP_CLONE_VS:
      job->vs = rp_clone_template(&p->vs);
#if 0 /* Rust now drives these attribute passes. */
      NIR_PASS(_, job->vs, nir_lower_returns);
#endif
#if 0 /* Rust starts the base vertex pass immediately after lowering returns. */
      NIR_PASS(_, job->vs, nir_shader_intrinsics_pass, rp_lower_base_vertex, nir_metadata_control_flow, NULL);
#endif
      break;
#if 0 /* Rust drives the attribute passes directly. */
   case RP_LOWER_POINT_SIZE: rp_lower_point_size(job->vs); break;
#endif
#if 0 /* Rust walks this stage's texture pass before validation. */
   case RP_LOWER_VS: {
      struct lower_ctx lv = {
         .tex_fmt = key->vertex.format, .tex_swz = key->vertex.swizzle, .smp = key->vertex.sampler,
         .ubo = true, .unbound_zero = true, .mip_used = &v->mip_used, .mip_slot_base = MFCS_MAX_TEXTURES,
         .tex_mem_base = RP_UBO_VS_TEX, .tex_param_base = 0, .err = v->err, .err_size = sizeof(v->err),
      };
      NIR_PASS(_, job->vs, nir_shader_instructions_pass, lower_instr, nir_metadata_none, &lv);
      return !lv.failed;
   }
#endif
   case RP_PREPARE_VS:
      job->vs->info.num_textures = 0;
      job->vs->info.num_images = 0;
      nir_validate_shader(job->vs, "mfrp vs");
#if 0 /* Rust prepares the source before copying the multisample state. */
      mf_vs_prepare(&g_dev, job->vs);
      job->ms = p->ms;
      job->ms.points = key->points;
      job->ms.clip_distances = job->vs->info.clip_distance_array_size;
#endif
      break;
   case RP_FREE_FS: ralloc_free(job->fs); break;
   case RP_FREE_VS: ralloc_free(job->vs); break;
#if 0 /* The Rust compiler transfers the fragment directly to V3D. */
   case RP_COMPILE_LAYER_FS: {
      const uint64_t tf = rp_now_us();
      if (!mf_pipeline_compile_fs_targets_cb(&g_dev, job->fs, p->nattrs, p->attr_comps, p->rt_fmt, p->nrt,
                                             v->tex32, &job->ms, NULL, NULL, &v->rp, g_log))
         return false;
      job->fs_us = rp_now_us() - tf;
      break;
   }
   case RP_COMPILE_LAYER_VS:
      return mf_pipeline_compile_layered_vertex(&g_dev, job->vs, primitive, &v->rp, g_log);
   case RP_START_CS:
      job->coordinate.vs_bin = nir_shader_clone(NULL, job->vs);
      return rp_thread_start(&job->coordinate_thread, rp_cs_thread, &job->coordinate, false);
#endif
   case RP_START_CS:
      job->coordinate.work = (struct pectin_vertex_work){
         .dev = &g_dev, .source = nir_shader_clone(NULL, job->vs), .output = &job->coordinate.cs,
         .log = g_log, .now = rp_now_us,
      };
      return rp_thread_start(&job->coordinate_thread, pectin_compile_vertex_worker, &job->coordinate.work, false);
#if 0 /* The Rust prediction borrows the slots on the fragment thread. */
   case RP_COMPILE_FS: {
      uint8_t comps[MFRP_MAX_ATTRS];
      for (unsigned i = 0; i < p->nattrs; i++)
         comps[i] = p->attr_comps[i];
      job->vertex = (struct rp_vs_job){ .p = p, .v = v, .vs = job->vs };
      const uint64_t tf = rp_now_us();
      const bool ok = mf_pipeline_compile_fs_targets_cb(&g_dev, job->fs, p->nattrs, comps, p->rt_fmt, p->nrt,
                                                        v->tex32, &job->ms, rp_fs_inputs_known, &job->vertex, &v->rp, g_log);
      job->fs_us = rp_now_us() - tf;
      return ok;
   }
#endif
   case RP_JOIN_CS:
      pthread_join(job->coordinate_thread, NULL);
      return job->coordinate.work.ok;
#if 0 /* An unstarted coordinate job runs directly on the Rust compiler thread. */
      return job->coordinate.ok;
   case RP_RUN_CS:
      rp_cs_thread(&job->coordinate);
      return job->coordinate.ok;
#endif
   case RP_VS_STARTED: return job->vertex.started;
   case RP_JOIN_VS:
      pthread_join(job->vertex.t, NULL);
      return job->vertex.work.ok;
#if 0 /* Rust times serial vertex compilation. */
   case RP_STOP_VS_TIMER: job->vs_us = rp_now_us() - job->start; break;
#endif

   default: return false;
   }
   return true;
}

/* The caller owns this compiling variant until both workers have joined and
 * it publishes the finished result under the pipeline lock. */
#if 0 /* Rust schedules both workers on one native stack job. */
static bool
rp_compile_variant(struct mfrp_pipeline *p, struct rp_variant *v)
{
   __atomic_fetch_add(&g_rp_ncompiles, 1, __ATOMIC_RELAXED);
   const struct rp_key *key = &v->key;
   const uint64_t t0 = rp_now_us();
   struct rp_compile_job storage = { .p = p, .v = v };
   struct rp_compile_job *job = &storage;
   const struct pectin_compile_options options = {
      .layer = key->layer_prim, .points = key->points, .xr = p->nrt && p->rt_fmt[0] == MF_FORMAT_BGR10_XR,
      .writes_color = p->fs.info.render_target_mask & 1, .stencil = p->fs.info.writes_stencil,
   };
   const uint8_t result = pectin_compile_variant(options, job, rp_compile_step, rp_vertex_step);
   switch (result) {
   case RP_INVALID_XR:
      snprintf(v->err, sizeof(v->err), "BGR10_XR requires a floating RGB or RGBA colour");
      return false;
   case RP_LOWER_FAILED:
      logf_("mfrp: %s: %s", p->name, v->err);
      return false;
   case RP_COMPILE_FAILED:
   case RP_LAYER_FAILED:
      snprintf(v->err, sizeof(v->err), "%s: %s", p->name, result == RP_LAYER_FAILED
               ? "V3D compile of the layered vertex stage failed" : "V3D compile failed");
      logf_("mfrp: %s", v->err);
      return false;
   case RP_LAYERED:
      logf_("mfrp: %s variant #%u%s: VS %u, layer GS %u (%s), FS %u QPU instructions (%llu ms: FS %llu)", p->name,
            v->serial, key->points ? " (points)" : "", v->rp.vs.qpu_count, v->rp.gs.qpu_count,
            key->layer_prim == 1 ? "points" : key->layer_prim == 2 ? "lines" : "triangles", v->rp.fs.qpu_count,
            (unsigned long long)((rp_now_us() - t0) / 1000), (unsigned long long)(job->fs_us / 1000));
      return true;
   }
   logf_("mfrp: %s variant #%u%s: VS %u%s, FS %u QPU instructions, spill %u bytes/thread, %u TMU units "
         "(%llu ms: FS %llu, CS %llu alongside, VS %llu%s)", p->name, v->serial, key->points ? " (points)" : "",
         v->rp.vs.qpu_count,
         result == RP_BORROWED ? " (shared)" : "", v->rp.fs.qpu_count, v->rp.spill_size_per_thread, v->nunits,
         (unsigned long long)((rp_now_us() - t0) / 1000), (unsigned long long)(job->fs_us / 1000),
         (unsigned long long)(job->coordinate.work.elapsed / 1000),
         (unsigned long long)((result == RP_PARALLEL ? job->vertex.work.elapsed : job->vs_us) / 1000),
         result == RP_PARALLEL ? " alongside" : "");
   return true;
}
#endif

static struct pectin_compile_options
rp_begin_compile(void *storage, struct mfrp_pipeline *p, struct rp_variant *v)
{
   __atomic_fetch_add(&g_rp_ncompiles, 1, __ATOMIC_RELAXED);
   const struct rp_key *key = &v->key;
   struct rp_compile_job *job = storage;
   *job = (struct rp_compile_job){ .p = p, .v = v, .t0 = rp_now_us() };
   return (struct pectin_compile_options){
#if 0 /* Rust selects XR packing and validates the first color output. */
      .layer = key->layer_prim, .points = key->points, .xr = p->nrt && p->rt_fmt[0] == MF_FORMAT_BGR10_XR,
      .writes_color = p->fs.info.render_target_mask & 1, .stencil = p->fs.info.writes_stencil,
#else
      .layer = key->layer_prim, .points = key->points, .stencil = p->fs.info.writes_stencil,
      .targets = p->nrt, .first = p->rt_fmt[0], .outputs = p->fs.info.render_target_mask,
#endif
   };
}

#if 0 /* Rust reports the outcome before publishing the variant. */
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
#endif

static struct pectin_compile_stats
rp_compile_stats(const void *storage)
{
   const struct rp_compile_job *job = storage;
   const struct rp_variant *v = job->v;
   return (struct pectin_compile_stats){
      .start = job->t0, .fragment = job->fs_us,
      .coordinate = job->coordinate.work.elapsed, .parallel = job->vertex.work.elapsed,
      .vs = v->rp.vs.qpu_count, .gs = v->rp.gs.qpu_count, .fs = v->rp.fs.qpu_count,
      .spill = v->rp.spill_size_per_thread, .units = v->nunits,
   };
}

#ifdef PECTIN_COMPILER_COMPARISON /* The priority fixture runs a native translation. */
static void
rp_translating_locked(struct mfrp_pipeline *p)
{
   p->xlate = RP_X_RUNNING;
   p->runner = pthread_self();
}

#endif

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
#if 0 /* Rust publishes the result after both workers have joined. */
static void
rp_run_variant(struct mfrp_pipeline *p, struct rp_variant *v)
{
   const bool ok = rp_compile_variant(p, v);
   pthread_mutex_lock(&p->lock);
   v->ok = ok;
   v->state = RP_V_DONE;
   pthread_cond_broadcast(&p->cond);
   pthread_mutex_unlock(&p->lock);
}

static struct rp_variant *
rp_new_variant_locked(struct mfrp_pipeline *p, const struct rp_key *key, enum rp_variant_state state)
{
   struct rp_variant *v = calloc(1, sizeof(*v));
   if (!v)
      return NULL;
   v->key = *key;
   v->state = state;
   v->runner = pthread_self();
   v->next = p->variants;
   p->variants = v;
   v->serial = ++p->nvariants;
   return v;
}

struct rp_variant_cursor {
   struct rp_variant *next, *current;
};

static const struct rp_key *
rp_variant_next(void *data)
{
   struct rp_variant_cursor *cursor = data;
   cursor->current = cursor->next;
   if (!cursor->current)
      return NULL;
   cursor->next = cursor->current->next;
   return &cursor->current->key;
}

static struct rp_variant *
rp_find_variant_locked(struct mfrp_pipeline *p, const struct rp_key *key)
{
   struct rp_variant_cursor cursor = { .next = p->variants };
   return pectin_render_find(key, &cursor, rp_variant_next) ? cursor.current : NULL;
}
#endif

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

#if 0 /* Rust owns the locked variant claim, wait loop and result. */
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
#if 0 /* Rust installs the claimed variant before releasing the lock. */
   case RP_CREATE_VARIANT:
      job->v = rp_new_variant_locked(p, job->key, RP_V_COMPILING);
      return job->v != NULL;
#endif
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
#if 0 /* Rust owns scheduling until the result is published. */
   case RP_COMPILE_VARIANT:
      rp_run_variant(p, v);
      return true;
#endif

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

#endif

/* The native runner identity and QoS override must stay paired across a wait.
 * A null variant selects the translator that owns the entire pipeline. */
static void
rp_claim_runner(struct mfrp_pipeline *p, struct rp_variant *v)
{
   if (v)
      v->runner = pthread_self();
   else
      p->runner = pthread_self();
}

static uint8_t
rp_wait_runner(struct mfrp_pipeline *p, const struct rp_variant *v)
{
   rp_wait_locked(p, v ? v->runner : p->runner);
   return p->xlate;
}

#if 0 /* Rust now claims the variant and schedules the request. */
/* The worker already holds the queued variant. A draw or prediction must
 * look it up and claim it under the same lock, before cancellation can free it. */
static struct rp_variant *
rp_request_variant(struct rp_variant_request *job, uint8_t request)
{
   struct mfrp_pipeline *p = job->p;
   pthread_mutex_lock(&p->lock);
   if (request != RP_WORKER)
      job->v = rp_find_variant_locked(p, job->key);
   const uint8_t state = job->v ? job->v->state : RP_V_MISSING;
   return pectin_schedule_variant(state, request, p->refs.destroyed, job, rp_variant_step) ? job->v : NULL;
}

static struct rp_variant *
rp_get_variant(struct mfrp_pipeline *p, const struct rp_key *key, char *err, size_t err_size)
{
   struct rp_variant_request job = { .p = p, .key = key, .err = err, .err_size = err_size };
   return rp_request_variant(&job, RP_DRAW);
}
#endif

#ifdef PECTIN_COMPILER_COMPARISON
static inline struct rp_variant *
rp_get_variant(struct mfrp_pipeline *p, const struct rp_key *key, char *err, size_t err_size)
{
   struct rp_compile_job job;
   return pectin_test_variant(&rp_variant_ops, p, key, err, err_size, &job);
}
#endif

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

#if 0 /* Rust applies the thread limit only when there is no idle worker. */
static unsigned
rp_compile_threads(void)
{
   const char *e = getenv("MFRP_COMPILE_THREADS");
   const int setting = e && *e ? atoi(e) : 0;
   return pectin_compile_threads(setting, g_rp_thread_limit, rp_active_cpus);
}
#endif

#if 0 /* Retain the previous compile limit interface for upstream comparison. */
static struct pectin_worker_settings
rp_worker_settings(void)
{
   const char *e = getenv("MFRP_COMPILE_THREADS");
   return (struct pectin_worker_settings){e && *e ? atoi(e) : 0, g_rp_thread_limit};
}
#endif

#if 0 /* Rust owns pop, wait, scratch reuse and release for the worker lifetime. */
static void *
rp_compile_worker(void *arg)
{
   (void)arg;
   pthread_mutex_lock(&g_rpq_lock);
   for (;;) {
      while (!g_rpq.head) {
         g_rpq_idle++;
         pthread_cond_wait(&g_rpq_cond, &g_rpq_lock);
         g_rpq_idle--;
      }
      struct rp_job *j = pectin_compile_pop(&g_rpq);
      pthread_mutex_unlock(&g_rpq_lock);

      struct mfrp_pipeline *p = j->p;
      struct rp_variant *v = j->v;
      free(j);
#if 0 /* Rust consumes the job reference after translation or compilation. */
      if (!v) {
         /* a deferred pipeline's translation */
         pthread_mutex_lock(&p->lock);
         const uint8_t action = pectin_translation_action(p->xlate, RP_WORKER, p->refs.destroyed);
         if (action == RP_RUN)
            rp_translating_locked(p);
         else if (action == RP_RESET)
            p->xlate = RP_X_PENDING;
         pthread_mutex_unlock(&p->lock);
         if (action == RP_RUN)
            rp_run_translate(p);
      } else {
         struct rp_variant_request job = { .p = p, .v = v };
         rp_request_variant(&job, RP_WORKER);
      }
      pectin_pipeline_release(&rp_lifetime_ops, p, false, false);
#endif

      struct rp_compile_job work;
      pectin_pipeline_work(&rp_variant_ops, &rp_lifetime_ops, p, v, &work);
      pthread_mutex_lock(&g_rpq_lock);
   }
   return NULL;
}
#endif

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

#if 0 /* Rust retains each accepted job before transferring it to the queue. */
static bool
rp_enqueue(struct rp_job *j)
{
   pthread_mutex_lock(&g_rpq_lock);
   pectin_compile_push(&g_rpq, j);
   const bool no_thread = pectin_assign_worker(&g_rpq_threads, g_rpq_idle, rp_compile_threads, rp_start_compile_worker);
   pthread_cond_signal(&g_rpq_cond);
   pthread_mutex_unlock(&g_rpq_lock);
   return no_thread;
}

struct rp_queue_request {
   struct rp_job *job;
   const struct rp_key *key;
};

static bool
rp_queue_step(void *data, uint8_t step)
{
   struct rp_queue_request *request = data;
   struct rp_job *j = request->job;
   struct mfrp_pipeline *p = j->p;
   switch (step) {
   case RP_JOB_CREATE_VARIANT:
      j->v = rp_new_variant_locked(p, request->key, RP_V_QUEUED);
      return j->v != NULL;
   case RP_JOB_MARK_TRANSLATION:
      p->xlate = RP_X_QUEUED;
      break;
   case RP_JOB_RETAIN:
      p->refs = pectin_pipeline_refs(p->refs, RP_REF_QUEUE);
      break;
   case RP_JOB_UNLOCK:
      pthread_mutex_unlock(&p->lock);
      break;
   case RP_JOB_PUBLISH:
      /* A worker can free the job as soon as rp_enqueue unlocks. */
      if (rp_enqueue(j))
         logf_("mfrp: %s: no compile thread, %s at its first draw", p->name, request->key ? "compiled" : "translated");
      break;
   case RP_JOB_DISCARD:
      free(j);
      break;
   default: abort();
   }
   return true;
}

static void
rp_queue_job(struct mfrp_pipeline *p, const struct rp_key *key)
{
   struct rp_job *j = calloc(1, sizeof(*j));
   if (!j)
      return;
   j->p = p;
   struct rp_queue_request request = { .job = j, .key = key };
   pthread_mutex_lock(&p->lock);
   pectin_queue_job(key != NULL, p->xlate, p->refs.destroyed, &request, rp_queue_step);
}

static void
rp_queue_compile(struct mfrp_pipeline *p, const struct rp_key *key)
{
   rp_queue_job(p, key);
}

/* ---- deferred translation ------------------------------------------------ */

static void
rp_queue_translate(struct mfrp_pipeline *p)
{
   rp_queue_job(p, NULL);
}
#endif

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

#if 0 /* Rust owns both kinds of queued claim. */
static bool
rp_job_variant(struct rp_job *job, const struct rp_key *key)
{
   job->v = rp_new_variant_locked(job->p, key, RP_V_QUEUED);
   return job->v != NULL;
}

static void
rp_job_translation(struct mfrp_pipeline *p)
{
   p->xlate = RP_X_QUEUED;
}
#endif

#if 0 /* Rust reports the kind of work deferred to the first draw. */
static void
rp_no_compile_thread(struct mfrp_pipeline *p, bool variant)
{
   logf_("mfrp: %s: no compile thread, %s at its first draw", p->name, variant ? "compiled" : "translated");
}
#endif

static void
rp_free_job(struct rp_job *job)
{
   free(job);
}

/* ---- deferred translation ------------------------------------------------ */

#if 0 /* Rust publishes translation results under the pipeline lock. */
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
#if 0 /* The worker now translates the retained descriptor directly. */
   case RP_TRANSLATE:
      return rp_translate(p, p->ddesc, job->err, sizeof(job->err));
#endif
   case RP_DISCARD_TEMPLATES:
      logf_("mfrp: pipeline %s refused: %s", p->name, job->err);
      ralloc_free(p->vs.tmpl);
      ralloc_free(p->fs.tmpl);
      p->vs.tmpl = p->fs.tmpl = NULL;
      return true;
#if 0 /* Rust collects the fields before publication. */
   case RP_FIND_FIELDS:
      rp_find_fields(p);
      return true;
#endif
   case RP_PUBLISH_FAILURE:
   case RP_PUBLISH_SUCCESS:
      pthread_mutex_lock(&p->lock);
      p->xlate = step == RP_PUBLISH_SUCCESS ? RP_X_DONE : RP_X_FAILED;
      if (step == RP_PUBLISH_FAILURE)
         snprintf(p->xlate_err, sizeof(p->xlate_err), "%s", job->err[0] ? job->err : "the AIR does not translate");
      pthread_cond_broadcast(&p->cond);
      pthread_mutex_unlock(&p->lock);
      return true;
#if 0 /* Rust predicts the key after publication. */
   case RP_PREDICT_KEY:
      return rp_predict_key(p, &job->prediction);
   case RP_COMPILE_PREDICTION: {
      struct rp_variant_request prediction = { .p = p, .key = &job->prediction };
      rp_request_variant(&prediction, RP_PREDICT);
      return true;
   }
#endif

   default: abort();
   }
}

#if 0 /* The translation state machine runs in Rust. */
/* The caller set RP_X_RUNNING and retains p through prediction. */
static void
rp_run_translate(struct mfrp_pipeline *p)
{
   struct rp_translation job = { .p = p };
   pectin_run_translation(p->ddesc->fs_config, &job, rp_translation_step);
}
#endif

static uint8_t
rp_advance_translation(void *data, uint8_t action)
{
   struct mfrp_pipeline *p = data;
   if (action == RP_RUN) {
      rp_translating_locked(p);
#if 0 /* Rust runs translation outside the lock. */
      pthread_mutex_unlock(&p->lock);
      rp_run_translate(p);
      pthread_mutex_lock(&p->lock);
#endif
   } else if (action == RP_RESET) {
      p->xlate = RP_X_PENDING;
   } else {
      rp_wait_locked(p, p->runner);
   }
   return p->xlate;
}

#endif

static void
rp_discard_templates(struct mfrp_pipeline *p, const char *error)
{
   rp_creation_refused(p, error);
#if 0 /* Use the same teardown as successful cache restoration. */
   ralloc_free(p->vs.tmpl);
   ralloc_free(p->fs.tmpl);
   p->vs.tmpl = p->fs.tmpl = NULL;
#endif
   rp_release_templates(p);
}

#ifdef PECTIN_COMPILER_COMPARISON /* The configuration fixture directly waits for translation. */
static bool
rp_ensure_translated(struct mfrp_pipeline *p, char *err, size_t err_size)
{
#if 0 /* Rust loops across waits, translation and prediction. */
   pthread_mutex_lock(&p->lock);
   const bool ok = pectin_ensure_translated(p->xlate, p, rp_advance_translation);
   if (!ok)
      snprintf(err, err_size, "%s", p->xlate_err);
   pthread_mutex_unlock(&p->lock);
   return ok;
#else
   struct rp_compile_job work;
   return pectin_pipeline_ensure(&rp_variant_ops, p, err, err_size, &work);
#endif
}
#endif

uint32_t
mfrp_pipeline_unsampled_textures(struct mfrp_pipeline *p, int stage)
{
#if 0 /* Read the stage masks only after the Rust translation request succeeds. */
   char err[256];
   if (!rp_ensure_translated(p, err, sizeof(err)))
      return 0;
   return pectin_render_unsampled(stage != 0, p->vs.tex_mask, p->fs.tex_mask, p->fs.tmu_tex_mask);
#else
   struct rp_compile_job work;
   return pectin_pipeline_unsampled(&rp_variant_ops, p, stage != 0, &work);
#endif
}

#if 0 /* Rust retains the disk key only for the synchronous Mesa digest. */
static bool
rp_disk_key(const struct mfrp_pipeline_desc *d, uint8_t digest[32])
{
   /* Rust has checked both stages are present and unlinked. Disk keys
    * omit both addresses and hash the module bytes instead. */
   const struct pectin_pipeline_key k = pectin_render_share_key(d, true);
   if (!k.b)
      return false;
   struct mesa_blake3 b;
   _mesa_blake3_init(&b);
   _mesa_blake3_update(&b, k.b, k.n);
   _mesa_blake3_update(&b, d->vs_bitcode, d->vs_size);
   _mesa_blake3_update(&b, d->fs_bitcode, d->fs_size);
   _mesa_blake3_final(&b, digest);
   pectin_release_key(k);
   return true;
}
#endif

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

#if 0 /* The registry owner now reads the key and successor fields directly. */
static const struct pectin_pipeline_key *
rp_next_share_key(struct mfrp_pipeline **cursor)
{
   struct mfrp_pipeline *p = *cursor;
   *cursor = p->share_next;
   return &p->share_key;
}
#endif

#if 0 /* Rust retains matches under the registry lock and queues misses after unlock. */
static struct mfrp_pipeline *
rp_deferred_create(struct mfrp_pipeline *p, const struct mfrp_pipeline_desc *d, char *err, size_t err_size)
{
   const struct pectin_pipeline_key k = pectin_render_share_key(d, false);
   struct mfrp_pipeline *q = NULL;
   if (!k.b || !pectin_deferred_names(d, p->dname) || !(p->ddesc = malloc(sizeof(*p->ddesc)))) {
      snprintf(err, err_size, "out of memory");
      goto discard;
   }
   pthread_mutex_lock(&g_rp_share_lock);
   q = pectin_share_deferred(g_rp_share, &k, rp_next_share_key, d, p->ddesc, p->dname, p->dconst);
   if (q) {
      pthread_mutex_lock(&q->lock);
      q->refs = pectin_pipeline_refs(q->refs, RP_REF_SHARE);
      pthread_mutex_unlock(&q->lock);
      pthread_mutex_unlock(&g_rp_share_lock);
      goto discard;
   }
   p->share_key = k;
   p->xlate = RP_X_PENDING;
   p->share_next = g_rp_share;
   g_rp_share = p;
   pthread_mutex_unlock(&g_rp_share_lock);
   rp_queue_translate(p);
   return p;

discard:
   pectin_release_key(k);
   pthread_mutex_lock(&g_lock);
   rp_destroy_locked(p);
   pthread_mutex_unlock(&g_lock);
   return q;
}
#endif

#if 0 /* The native allocator now supplies the fresh fields directly. */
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
#endif

#if 0 /* Rust publishes complete pipelines in newest-first order. */
static void
rp_insert_pipeline(struct mfrp_pipeline *p, struct pectin_pipeline_key key)
{
   p->share_key = key;
   p->xlate = RP_X_PENDING;
   p->share_next = g_rp_share;
   g_rp_share = p;
}
#endif

#if 0 /* Production and comparison use the same template operations in template_pass.h. */
/* The translation context, shaders and key stay live only for the duration
 * of the corresponding synchronous operations. No graph is published here. */
struct pectin_template_ops {
   uint64_t (*begin)(struct mfrp_pipeline *);
   bool (*apply)(struct rp_translate_context *, uint8_t);
   struct rp_air_cache (*digest)(const struct rp_translate_context *, const struct pectin_pipeline_key *);
   const struct rp_template_storage *storage;
   struct rp_vertex_position (*position)(struct mfrp_pipeline *);
   nir_variable *(*create_position)(struct mfrp_pipeline *, const char *);
   void (*write_position)(nir_function_impl *, nir_variable *, const float [4], uint32_t);
   struct rp_validation (*inputs)(const struct rp_translate_context *);
   bool (*float_input)(const struct mfrp_pipeline *, uint8_t);
   void (*append)(struct mfrp_pipeline *, const struct mfrp_pipeline_desc *, uint8_t, uint8_t, uint8_t);
   struct rp_inspection (*inspect)(struct mfrp_pipeline *);
   void (*hash)(const struct mfrp_pipeline_desc *, uint8_t [32]);
   pectin_next_texture next_texture;
   void (*publish)(const struct rp_translate_context *, const struct pectin_texture_usage *,
                   const struct pectin_texture_usage *, const struct pectin_texture_usage *);
   struct pectin_air_stage (*stage)(const struct rp_translate_context *, bool);
};
_Static_assert(sizeof(struct pectin_template_ops) == 120 && _Alignof(struct pectin_template_ops) == 8 &&
               offsetof(struct pectin_template_ops, begin) == 0 && offsetof(struct pectin_template_ops, apply) == 8 &&
               offsetof(struct pectin_template_ops, digest) == 16 && offsetof(struct pectin_template_ops, storage) == 24 &&
               offsetof(struct pectin_template_ops, position) == 32 && offsetof(struct pectin_template_ops, create_position) == 40 &&
               offsetof(struct pectin_template_ops, write_position) == 48 && offsetof(struct pectin_template_ops, inputs) == 56 &&
               offsetof(struct pectin_template_ops, float_input) == 64 &&
               offsetof(struct pectin_template_ops, append) == 72 &&
               offsetof(struct pectin_template_ops, inspect) == 80 && offsetof(struct pectin_template_ops, hash) == 88 &&
               offsetof(struct pectin_template_ops, next_texture) == 96 && offsetof(struct pectin_template_ops, publish) == 104 &&
               offsetof(struct pectin_template_ops, stage) == 112, "template operations");
#endif

static const struct pectin_template_ops rp_template_ops = {
   .begin = rp_template_fields, .lock = rp_lock_frontend, .digest = rp_disk_digest,
   .storage = &rp_template_storage_ops, .position = rp_vertex_position,
   .create_position = rp_create_position, .write_position = rp_write_position, .inputs = rp_shader_inputs,
   .float_input = rp_float_input, .append = rp_append_attribute,
   .inspect = rp_inspect_templates, .hash = rp_vertex_digest,
   .next_texture = next_texture, .publish = rp_publish_masks, .stage = rp_air_stage,
   .unlock = rp_unlock_frontend, .empty = rp_empty_fragment, .read_only = rp_publish_read_only,
   .release = rp_release_templates, .now = rp_now_us, .log = logf_,
};

static const struct pectin_creation_ops rp_creation_ops = {
   .lifetime = &rp_lifetime_ops, .allocate = rp_allocate_pipeline, .colors = rp_set_pipeline_colors,
   .reserve = rp_allocate_descriptor, .count_translation = rp_count_translation,
   .refused = rp_creation_refused, .templates = &rp_template_ops,
};

#if 0 /* Retain the previous compile limit interface for upstream comparison. */
void
mfrp_set_compile_threads(unsigned n)
{
   g_rp_thread_limit = n;
}
#endif

#if 0 /* Rust detaches the queue and applies cancellation under the pipeline lock. */
static uint8_t
rp_lock_cancel(struct rp_job *j, uint8_t *translation)
{
   pthread_mutex_lock(&j->p->lock);
   *translation = j->p->xlate;
   return j->v ? j->v->state : RP_V_MISSING;
}

static void
rp_finish_cancel(struct rp_job *j, uint8_t action)
{
   struct mfrp_pipeline *p = j->p;
   if (action == RP_RESET) {
      p->xlate = RP_X_PENDING;
   } else if (action == RP_FORGET) {
      for (struct rp_variant **pv = &p->variants; *pv; pv = &(*pv)->next)
         if (*pv == j->v) {
            *pv = j->v->next;
            break;
         }
      free(j->v);
   }
   pthread_mutex_unlock(&p->lock);
}
#endif

static struct pectin_pipeline_fields
rp_pipeline_fields(struct mfrp_pipeline *p)
{
   _Static_assert(sizeof(p->xlate_err) == 256, "pipeline error capacity");
   return (struct pectin_pipeline_fields){
      &p->share_next, &p->share_key, &p->xlate, &p->variants, &p->nvariants, p->name, p->xlate_err,
   };
}

static struct pectin_variant_fields
rp_variant_fields(struct rp_variant *v)
{
   _Static_assert(sizeof(v->err) == 256, "variant error capacity");
   return (struct pectin_variant_fields){&v->next, &v->key, &v->state, &v->ok, &v->serial, v->err};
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
   .log = logf_, .free = rp_free_job,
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
#if 0 /* Rust combines both read-only flags with the join requirements. */
   const bool ok = p->xlate == RP_X_DONE &&
                   pectin_render_can_join(p->qc_fixed_position, mfrp_pipeline_writes_memory(p),
                                          p->vs.tex_mask, p->fs.tex_mask);
#endif
   bool ok = false;
   if (p->xlate == RP_X_DONE) {
      const bool vertex = __atomic_load_n(&p->vs.read_only, __ATOMIC_RELAXED);
      const bool fragment = __atomic_load_n(&p->fs.read_only, __ATOMIC_RELAXED);
      ok = pectin_render_can_join(p->qc_fixed_position, vertex, fragment, p->vs.tex_mask, p->fs.tex_mask);
   }
   pthread_mutex_unlock(&p->lock);
   return ok;
}

#ifdef PECTIN_COMPILER_COMPARISON
static inline void
rp_config_key(const struct mfrp_draw_state *st, struct rp_key *key)
{
   pectin_render_config_key(key, st->fs_config_size, st->fs_config, st->stencil_step);
}
#endif

static struct pectin_key_stage
rp_key_stage(const struct rp_stage *stage, const struct mfrp_stage_bindings *bindings)
{
   return (struct pectin_key_stage){
      .tex_mask = stage->tex_mask, .smp_mask = stage->smp_mask, .inline_count = stage->info.inline_sampler_count,
      .dimensions = stage->info.texture_dim, .inline_bits = stage->info.inline_sampler_bits,
      .textures = bindings->textures, .samplers = bindings->samplers,
   };
}

#if 0 /* Rust builds, validates and configures each key. */
static bool
rp_build_key(const struct mfrp_pipeline *p, const struct mfrp_draw_state *st, const struct mfrp_stage_bindings *vb,
             const struct mfrp_stage_bindings *fb, struct pectin_primitive prim, struct rp_key *key,
             struct sampler_key *original, char *err, size_t err_size)
{
   const struct pectin_key_stage stages[2] = { rp_key_stage(&p->vs, vb), rp_key_stage(&p->fs, fb) };
   const struct pectin_key_state state = {
      .raster_mask = st ? st->raster_fragment_mask : 0,
      .tmu_textures = p->fs.tmu_tex_mask, .tmu_samplers = p->fs.tmu_smp_mask,
      .layer_prim = prim.layer_prim, .points = prim.points, .prediction = !st,
   };
   const struct pectin_stage_status binding =
      pectin_render_key(key, state, stages, p->fs.tmu_tex_smp, original, _mesa_half_to_float);
   if (binding.status != PECTIN_BIND_READY) {
      const struct mfcs_texture *texture = &stages[binding.fragment].textures[binding.slot];
      const struct pectin_pass_diagnostic reason =
         pectin_binding_diagnostic(binding.status, binding.slot, binding.expected, 0, true, texture);
      snprintf(err, err_size, "%s: %s %s", p->name, binding.fragment ? "fragment" : "vertex", reason.text);
      return false;
   }
   if (st)
      rp_config_key(st, key);
   return true;
}
#endif

static struct pectin_variant_shader
rp_variant_shader(const struct mfrp_pipeline *p)
{
   return (struct pectin_variant_shader){
      .io = rp_shader_io(p), .topology = p->topology_class, .vertex_only = p->vertex_only,
      .vs_tex = p->vs.tex_mask, .vs_smp = p->vs.smp_mask, .fs_tex = p->fs.tex_mask, .fs_smp = p->fs.smp_mask,
      .tmu_tex = p->fs.tmu_tex_mask, .tmu_smp = p->fs.tmu_smp_mask, .texture_samplers = p->fs.tmu_tex_smp,
      .name = p->name,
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

#if 0 /* Rust reports rejected bindings and primitives directly. */
static void
rp_variant_error(const struct mfrp_pipeline *p, char *err, size_t err_size, bool fragment,
                 const struct pectin_pass_diagnostic *reason, uint8_t primitive)
{
   if (reason)
      snprintf(err, err_size, "%s: %s %s", p->name, fragment ? "fragment" : "vertex", reason->text);
   else
      snprintf(err, err_size, "primitive type %u is not supported", primitive);
}
#endif

#if 0 /* Rust uses the shared variant projection for both lookup and cancellation. */
static struct rp_variant *
rp_variant_head(struct mfrp_pipeline *p)
{
   return p->variants;
}

static uint8_t
rp_variant_status(struct rp_variant *v, bool *ok)
{
   *ok = v && v->state == RP_V_DONE && v->ok;
   return v ? v->state : RP_V_MISSING;
}
#endif

#if 0 /* Rust lends the private worker error span and copies the published result. */
static struct pectin_template_source
rp_worker_source(void *data)
{
   struct rp_translation *job = data;
   rp_count_translation();
   return (struct pectin_template_source){job->p, job->p->ddesc, job->err, sizeof(job->err)};
}

static void
rp_translation_error(const struct mfrp_pipeline *p, char *err, size_t err_size)
{
   snprintf(err, err_size, "%s", p->xlate_err);
}

#endif

static const struct mfrp_pipeline_desc *
rp_worker_descriptor(const struct mfrp_pipeline *p)
{
   rp_count_translation();
   return p->ddesc;
}

/* Polling can inspect the published list and enqueue a copy of a missing
 * key. It has no access to the compiler, wait or translation callbacks. */
static const struct pectin_variant_lookup rp_variant_lookup = {
   .jobs = &rp_pipeline_jobs, .shader = rp_variant_shader, .stages = rp_variant_stages,
   .half_to_float = _mesa_half_to_float, .config = rp_variant_config,
};

static const struct pectin_lender_ops rp_lenders = {
   .lookup = &rp_variant_lookup, .key = rp_variant_key, .pipeline = rp_lender_pipeline,
   .predict = rp_predict_vertex, .target = rp_fragment_target, .now = rp_now_us,
};

static const struct pectin_variant_ops rp_variant_ops = {
   .lenders = &rp_lenders, .prediction = rp_prediction_bindings, .free_prediction = free,
   .values = rp_variant_values, .claim = rp_claim_runner,
   .begin = rp_begin_compile, .compile = rp_compile_step, .vertex = rp_vertex_target, .stats = rp_compile_stats,
   .wait = rp_wait_runner, .descriptor = rp_worker_descriptor,
   .discard = rp_discard_templates, .templates = &rp_template_ops,
   .fragments = &rp_fragment_ops, .attributes = &rp_attribute_ops, .open = rp_open_pass,
};

#ifdef PECTIN_COMPILER_COMPARISON
/* Which of the values that the fragment function reads are 0 or 1 in this draw. */
static inline bool
rp_values_key(const struct mfrp_pipeline *p, const struct mfrp_draw_state *st, struct rp_key *key)
{
   return pectin_render_values_key(key, p->field, p->nfields, st->fs.buffers);
}

#if 0 /* Rust owns demand tracking, polling and queuing. */
/* The version of the fragment function for the values of this draw, if it is compiled. 'key' is the general one's. */
static struct rp_variant *
rp_values_variant(struct mfrp_pipeline *p, const struct mfrp_draw_state *st, const struct rp_key *key)
{
   struct rp_key k = *key;
   if (!st->fs_values || !rp_values_key(p, st, &k))
      return NULL;
   pthread_mutex_lock(&p->lock);
   struct rp_variant *v = rp_find_variant_locked(p, &k);
   const uint8_t action = pectin_render_values_action(&k, v ? v->state : RP_V_MISSING,
                                                      v && v->state == RP_V_DONE && v->ok,
                                                      p->wanted, &p->nvalue_variants);
   if (action != RP_READY)
      v = NULL;
   pthread_mutex_unlock(&p->lock);
   if (action == RP_QUEUE)
      pectin_queue_job(&rp_pipeline_jobs, p, &k);
   return v;
}

struct rp_draw_poll {
   const struct mfrp_draw_state *st;
   char *err;
   size_t err_size;
   struct rp_key key;
};

/* The key is valid only after translation. Never carry an unclaimed variant
 * across the unlock, since cancellation can unlink and free queued variants. */
static uint8_t
rp_poll_variant(void *data)
{
   struct rp_draw_poll *poll = data;
   const struct mfrp_draw_state *st = poll->st;
   struct mfrp_pipeline *p = st->pipeline;
   struct rp_key *key = &poll->key;
   const struct pectin_primitive prim = pectin_render_predict(rp_shader_io(p), p->topology_class);
   if (!rp_build_key(p, st, &st->vs, &st->fs, prim, key, NULL, poll->err, poll->err_size))
      return RP_FAILED;
   pthread_mutex_lock(&p->lock);
   struct rp_variant *v = rp_find_variant_locked(p, key);
   const uint8_t action = pectin_variant_action(v ? v->state : RP_V_MISSING, RP_POLL,
                                                v && v->state == RP_V_DONE && v->ok, false);
   if (action == RP_FAILED)
      snprintf(poll->err, poll->err_size, "%s", v->err[0] ? v->err : "variant failed to compile");
   pthread_mutex_unlock(&p->lock);
   return action;
}

static bool
rp_still_missing(void *data)
{
   struct rp_draw_poll *poll = data;
   struct mfrp_pipeline *p = poll->st->pipeline;
   pthread_mutex_lock(&p->lock);
   const bool missing = !rp_find_variant_locked(p, &poll->key);
   pthread_mutex_unlock(&p->lock);
   return missing;
}
#endif

static inline struct rp_variant *
rp_values_variant(struct mfrp_pipeline *p, const struct mfrp_draw_state *st, const struct rp_key *key)
{
   return pectin_test_values(&rp_variant_ops, p, st, key);
}

static inline bool
rp_predict_key(struct mfrp_pipeline *p, struct rp_key *key)
{
   return pectin_test_prediction(&rp_variant_ops, p, key);
}
#endif

/* Whether the variant a draw with 'st' needs is compiled (1), still being or
 * waiting to be compiled (0: its compile is queued now if nobody started it),
 * or failed to compile (-1, the reason in err). A caller that must not wait
 * (WindowServer's frame) asks before mfrp_draw, which would compile it on the
 * spot or wait for it. With no compile thread a queued variant is compiled
 * at its draw: 1. */
int
mfrp_draw_ready(const struct mfrp_draw_state *st, char *err, size_t err_size)
{
#if 0 /* Rust rejects a missing pipeline before polling. */
   err[0] = 0;
   struct mfrp_pipeline *p = st->pipeline;
   if (!p) {
      snprintf(err, err_size, "draw without a pipeline");
      return -1;
   }
#if 0 /* Rust snapshots the translation and any failure under the same lock. */
   pthread_mutex_lock(&p->lock);
   const uint8_t translation = p->xlate;
   if (translation == RP_X_FAILED)
      snprintf(err, err_size, "%s", p->xlate_err);
   pthread_mutex_unlock(&p->lock);
   return pectin_pipeline_ready(&rp_variant_lookup, p, translation, st, err, err_size);
#else
   return pectin_pipeline_ready(&rp_variant_lookup, p, st, err, err_size);
#endif
#endif
   return pectin_pipeline_ready(&rp_variant_lookup, st->pipeline, st, err, err_size);
}

#if 0 /* Rust predicts the key directly from the published stages. */
/* The key of the variant a pipeline's draws will most likely use, if it can
 * be told without the draw's bindings: fragment textures all sampled through
 * the TMU (keyed by class only: pectin_texture_canonicalize), with their argument
 * samplers in the default (normalised) coordinate mode, and no vertex-stage
 * textures (keyed by their exact formats). A draw with other bindings simply
 * compiles its own variant. */
static bool
rp_predict_key(const struct mfrp_pipeline *p, struct rp_key *key)
{
   if (!pectin_render_predictable(p->vs.tex_mask, p->vs.smp_mask, p->fs.tex_mask, p->fs.smp_mask,
                                  p->fs.tmu_tex_mask, p->fs.tmu_smp_mask))
      return false;
   struct mfrp_stage_bindings *vb = calloc(2, sizeof(*vb));
   if (!vb)
      return false;
   struct mfrp_stage_bindings *fb = vb + 1;
   pectin_render_predict_bindings(p->fs.tex_mask, fb->textures);
   char err[64];
   const struct pectin_primitive prim = pectin_render_predict(rp_shader_io(p), p->topology_class);
   const bool ok = rp_build_key(p, NULL, vb, fb, prim, key, NULL, err, sizeof(err));
   free(vb);
   return ok;
}
#endif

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
#ifdef PECTIN_COMPILER_COMPARISON
static unsigned
rp_in_flight_limit(void)
{
   return pectin_in_flight_limit(rp_window_server());
}
#endif

#if 0 /* Retain the original pool selection from 6396074 for upstream comparison. */
/* A capacity break stores the current attachment and reloads it. Keep
 * layered, MSAA, depth/stencil and multiple-target apps on the large
 * lists to minimize intermediate stores. */
static bool
rp_compact(const struct mfrp_pass_desc *d, uint32_t nrt)
{
   if (rp_window_server())
      return true;
   const char *test = getenv("MFRP_COMPACT_TEST");
   if (test && !strcmp(test, "0"))
      return false;
   return nrt == 1 && d->samples <= 1 && d->layers <= 1 &&
          !d->depth.pixel_format && !d->stencil.pixel_format;
}

static struct mf_job_pool *
rp_pool_get(bool compact)
{
   /* Reuse a matching idle pool first. Resize an idle one rather than
    * have more pools than passes in flight need. */
   unsigned empty = RP_MAX_POOLS, idle = RP_MAX_POOLS, pick = RP_MAX_POOLS, pools = 0;
   for (unsigned i = 0; i < RP_MAX_POOLS; i++) {
      pools += g_rp_pools[i] != NULL;
      if (g_rp_pool_busy[i])
         continue;
      if (!g_rp_pools[i]) {
         if (empty == RP_MAX_POOLS)
            empty = i;
      } else if ((g_rp_pools[i]->bcl_size == 0) == compact) {
         pick = i;
         break;
      } else {
         idle = i;
      }
   }
   if (pick == RP_MAX_POOLS) {
      pick = empty != RP_MAX_POOLS && (idle == RP_MAX_POOLS || pools <= rp_in_flight_limit()) ? empty : idle;
      if (pick == RP_MAX_POOLS)
         return NULL;
      if (g_rp_pools[pick]) {
         mf_job_pool_finish(&g_dev, g_rp_pools[pick]);
      } else {
         g_rp_pools[pick] = calloc(1, sizeof(struct mf_job_pool));
         if (!g_rp_pools[pick])
            return NULL;
      }
      if (!compact) {
         g_rp_pools[pick]->bcl_size = 1u << 20;
         g_rp_pools[pick]->indirect_size = 8u << 20;
      }
   }
   g_rp_pool_busy[pick] = true;
   return g_rp_pools[pick];
}
#endif

static struct pectin_pool_snapshot
rp_pool_snapshot(void)
{
   const bool server = rp_window_server();
#if 0 /* Rust checks the compact test setting for non-server processes. */
   const char *test = server ? NULL : getenv("MFRP_COMPACT_TEST");
   const bool disabled = test && !strcmp(test, "0");
#endif
#if 0 /* Rust snapshots the tables and reserves an idle pool under g_lock. */
   struct pectin_pools pools = {0};
   for (unsigned i = 0; i < RP_MAX_POOLS; i++) {
      if (g_rp_pools[i])
         pools.allocated |= 1u << i;
      if (g_rp_pool_busy[i])
         pools.busy |= 1u << i;
      else if (g_rp_pools[i] && !g_rp_pools[i]->bcl_size)
         pools.compact |= 1u << i;
   }
   return (struct pectin_pool_snapshot){pools, server, disabled};
#else
   return (struct pectin_pool_snapshot){&g_rp_pools, &g_rp_pool_busy, &g_dev, calloc, server};
#endif
}

#if 0
static struct mf_job_pool *
rp_pool_reserve(struct pectin_pool_plan plan)
{
   const unsigned pick = plan.index;
   if (pick == UINT32_MAX)
      return NULL;
   if (plan.initialize) {
      if (g_rp_pools[pick]) {
         mf_job_pool_finish(&g_dev, g_rp_pools[pick]);
      } else {
         g_rp_pools[pick] = calloc(1, sizeof(struct mf_job_pool));
         if (!g_rp_pools[pick])
            return NULL;
      }
      g_rp_pools[pick]->bcl_size = plan.binning;
      g_rp_pools[pick]->indirect_size = plan.indirect;
   }
   g_rp_pool_busy[pick] = true;
   return g_rp_pools[pick];
}

/* Rust returns the pool after releasing all shadow pins. */
static void
rp_pool_put(struct mf_job_pool *pool)
{
   for (unsigned i = 0; i < RP_MAX_POOLS; i++)
      if (g_rp_pools[i] == pool)
         g_rp_pool_busy[i] = false;
}
#endif

/* Reusable BO pool for mfrp transient buffers (mfrp_tex shadows, mfrp_upload arenas, mfrp_zs)
 * to eliminate per-pass kernel BO alloc / zero-fill / dc civac / V3D MMU map+unmap churn.
 * Always called with g_lock held. */
static struct mf_bo *g_rp_bo_pool[RP_BO_POOL_MAX];
static uint32_t g_rp_bo_pool_n;

#if 0 /* Rust chooses the buffer and handles returns under g_lock. */
static struct pectin_bo_pool
rp_bo_pool_locked(void)
{
   struct pectin_bo_pool pool = { .count = g_rp_bo_pool_n };
   for (uint32_t i = 0; i < pool.count; i++) {
      const struct mf_bo *bo = g_rp_bo_pool[i];
      pool.size[i] = bo->size;
      if (bo->map)
         pool.mapped |= 1u << i;
   }
   return pool;
}

static struct mf_bo *
rp_bo_remove_locked(uint32_t index)
{
   struct mf_bo *bo = g_rp_bo_pool[index];
   for (uint32_t i = index + 1; i < g_rp_bo_pool_n; i++)
      g_rp_bo_pool[i - 1] = g_rp_bo_pool[i];
   g_rp_bo_pool[--g_rp_bo_pool_n] = NULL;
   return bo;
}

static struct mf_bo *
rp_bo_acquire_locked(uint32_t size, bool need_map, const char *tag, uint32_t best)
{
   if (best >= g_rp_bo_pool_n)
      return mf_bo_create_ex(&g_dev, size, tag, need_map);
   struct mf_bo *bo = rp_bo_remove_locked(best);
   bo->upload_bytes = 0;
   return bo;
}

static struct mf_bo *
rp_bo_take_locked(uint32_t size, bool need_map, const char *tag)
{
   const struct pectin_bo_pool pool = rp_bo_pool_locked();
   const uint32_t best = pectin_bo_take(&pool, size, need_map);
   return rp_bo_acquire_locked(size, need_map, tag, best);
}

static void
rp_bo_give_locked(struct mf_bo *bo)
{
   if (!bo)
      return;
   const struct pectin_bo_pool pool = rp_bo_pool_locked();
   const uint32_t evict = pectin_bo_give(&pool, bo->size);
   if (evict == UINT32_MAX) {
      mf_bo_destroy(&g_dev, bo);
      return;
   }
   for (uint32_t i = 0; i < evict; i++)
      mf_bo_destroy(&g_dev, rp_bo_remove_locked(0));
   g_rp_bo_pool[g_rp_bo_pool_n++] = bo;
}
#endif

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

#if 0 /* Rust detaches entries before freeing their final unpinned allocation. */
static void
shadow_cache_remove_at_locked(uint32_t idx)
{
   struct shadow_cache_ent *ent = g_shadow_cache[idx];
   g_shadow_cache_bytes -= ent->dst.bo ? ent->dst.bo->size : 0;
   for (uint32_t i = idx + 1u; i < g_shadow_cache_n; i++)
      g_shadow_cache[i - 1u] = g_shadow_cache[i];
   g_shadow_cache[--g_shadow_cache_n] = NULL;
   if (pectin_shadow_detach(ent)) {
      rp_bo_give_locked(ent->dst.bo);
      free(ent);
   }
}

static void
shadow_cache_clear_locked(void)
{
   for (uint32_t i = 0; i < g_shadow_cache_n; i++) {
      struct shadow_cache_ent *ent = g_shadow_cache[i];
      if (!ent) continue;
      if (pectin_shadow_detach(ent)) {
         if (ent->dst.bo && g_ok)
            mf_bo_destroy(&g_dev, ent->dst.bo);
         free(ent);
      }
      g_shadow_cache[i] = NULL;
   }
   g_shadow_cache_n = 0;
   g_shadow_cache_bytes = 0;
   for (uint32_t i = 0; i < g_rp_bo_pool_n; i++) {
      if (g_rp_bo_pool[i] && g_ok)
         mf_bo_destroy(&g_dev, g_rp_bo_pool[i]);
      g_rp_bo_pool[i] = NULL;
   }
   g_rp_bo_pool_n = 0;
}
#endif

#if 0 /* Rust snapshots live cache entries before applying the removal plan. */
static void
shadow_cache_slots_locked(struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX])
{
   for (uint32_t i = 0; i < g_shadow_cache_n; i++) {
      const struct shadow_cache_ent *ent = g_shadow_cache[i];
      slots[i] = (struct pectin_shadow_slot){
         .lru_tick = ent->lru_tick, .handle = ent->key.handle, .offset = ent->key.level_offset[0],
         .surface_id = ent->surface_id, .bytes = ent->dst.bo->size, .pins = ent->pins,
      };
   }
}

static void
shadow_cache_remove_locked(struct pectin_shadow_removals plan)
{
   for (uint32_t i = 0; i < plan.count; i++)
      shadow_cache_remove_at_locked(plan.index[i]);
}

static void
shadow_cache_invalidate_locked(uint32_t handle, uint32_t sid)
{
   struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX] = {0};
   shadow_cache_slots_locked(slots);
   shadow_cache_remove_locked(pectin_shadow_invalidate(slots, g_shadow_cache_n, handle, sid));
}

static void
shadow_cache_store_mip_locked(const struct mf_surface *rt, const struct mfcs_texture *root, uint64_t next_gen)
{
   struct pectin_mip_store store = {
      .next_gen = next_gen, .offset = rt->offset, .stride = rt->stride,
      .width = rt->width, .height = rt->height, .layers = root ? root->layers : 0,
      .is_2d = root && root->kind == MFCS_TEX_2D, .raster = rt->tiling == MF_TILING_RASTER,
   };
   shadow_cache_remove_locked(pectin_shadow_store_mip(g_shadow_cache, g_shadow_cache_n, rt->bo->handle,
                                                      root, rt->format, &store));
}
#endif

#if 0 /* The locked cache accesses V3D buffers directly. */
static uint32_t
rp_buffer_size(struct mf_bo *bo)
{
   return bo->size;
}

static void
rp_buffer_destroy(struct mf_bo *bo)
{
   mf_bo_destroy(&g_dev, bo);
}
#endif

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

#ifdef PECTIN_COMPILER_COMPARISON
static void
shadow_cache_clear_locked(void)
{
   pectin_test_cache_clear(&rp_cache_ops);
}

static void
shadow_cache_store_mip_locked(const struct mf_surface *rt, const struct mfcs_texture *root, uint64_t next_gen)
{
   pectin_test_cache_store(&rp_cache_ops, shadow_cache_mip(rt, root, next_gen));
}
#endif

#if 0 /* Retain the previous mip store, preparation and insertion for upstream comparison. */
static void
shadow_cache_store_mip_locked(const struct mf_surface *rt, const struct mfcs_texture *root, uint64_t next_gen)
{
   const struct pectin_shadow_key key = root ? pectin_shadow_key(root, rt->format) : (struct pectin_shadow_key){0};
   struct pectin_mip_store store = {
      .next_gen = next_gen, .offset = rt->offset, .stride = rt->stride,
      .width = rt->width, .height = rt->height, .layers = root ? root->layers : 0,
      .is_2d = root && root->kind == MFCS_TEX_2D, .raster = rt->tiling == MF_TILING_RASTER,
   };
   shadow_cache_remove_locked(pectin_shadow_store_mip(g_shadow_cache, g_shadow_cache_n, rt->bo->handle, &key, &store));
}

static bool
shadow_cache_prepare_locked(const struct pectin_shadow_key *key, uint32_t need)
{
   if (!pectin_shadow_cacheable(key->gen, need))
      return false;
   struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX] = {0};
   shadow_cache_slots_locked(slots);
   shadow_cache_remove_locked(pectin_shadow_evict(slots, g_shadow_cache_n, need, key->handle, key->level_offset[0]));
   return true;
}

static struct shadow_cache_ent *
shadow_cache_insert_locked(const struct pectin_shadow_key *key, uint32_t sid, const struct mf_surface *dst,
                           const struct mf_miptree *mt, const struct pectin_shadow_acquisition *plan)
{
   /* The pool can supply a larger allocation than the requested size. */
   if (!pectin_shadow_fits(g_shadow_cache_n, g_shadow_cache_bytes, dst->bo->size))
      return NULL;
   struct shadow_cache_ent *ent = calloc(1, sizeof(*ent));
   if (!ent)
      return NULL;
   ent->key = *key;
   ent->surface_id = sid;
   if (key->levels > 1)
      ent->mt = *mt;
   ent->dst = *dst;
   pectin_shadow_pin(ent, &g_shadow_lru, plan);
   g_shadow_cache[g_shadow_cache_n++] = ent;
   g_shadow_cache_bytes += dst->bo->size;
   return ent;
}
#endif

#if 0 /* Rust owns the transition from the last pin to storage release. */
static void
shadow_cache_unpin_locked(struct shadow_cache_ent *ent)
{
   if (!ent)
      return;
   const uint8_t action = pectin_shadow_unpin(ent);
   if (action == PECTIN_SHADOW_KEEP)
      return;
   if (action == PECTIN_SHADOW_REMOVE) {
      for (uint32_t i = 0; i < g_shadow_cache_n; i++) {
         if (g_shadow_cache[i] == ent) {
            shadow_cache_remove_at_locked(i);
            return;
         }
      }
   }
   rp_bo_give_locked(ent->dst.bo);
   free(ent);
}
#endif

#if 0 /* Retain the original TFU copy loop at 8995a54 for upstream comparison. */
static int
tfu_fill_shadow_locked(const struct mf_surface *src_l0, const struct mf_surface *dst_l0,
                       uint32_t levels, uint32_t copy_mask, const uint32_t level_offset[MFCS_MAX_LEVELS],
                       const uint32_t level_pitch[MFCS_MAX_LEVELS], const struct mf_miptree *mt,
                       uint32_t width, uint32_t height, uint32_t mtl, uint64_t *receipts, char *err, size_t err_size)
{
   if (mf_perf_tracing() && width >= 1280 && height >= 720)
      mf_perf_trace("S%u.%u/f%u/%ux%u/l%u/c%u", src_l0->bo->handle, src_l0->offset, mtl, width, height,
                    levels, (unsigned)src_l0->bo->no_sync);
   const uint64_t t0 = mf_perf_now_ns();
   struct mf_submit_tfu tfu;
   if (levels > 1) {
      /* Sync the source raster BO once before the mip loop instead of
       * re-syncing on every level (dst is an unmapped UIF shadow with no_sync=true). */
      if (!src_l0->bo->no_sync && g_dev.ops->bo_sync &&
          !g_dev.ops->bo_sync(g_dev.backend, src_l0->bo)) {
         snprintf(err, err_size, "mip chain source cache sync failed (%ux%u, format %u)", width, height, mtl);
         mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
         return 0;
      }
      for (uint32_t l = 0; l < levels; l++) {
         if (!(copy_mask & (1u << l)))
            continue;
         struct mf_surface src, dst;
         mf_surface_init_miptree_level(&dst, dst_l0->bo, 0, mt, l, dst_l0->format);
         mf_surface_init_raster(&src, src_l0->bo, level_offset[l], dst.width, dst.height, level_pitch[l],
                                src_l0->format);
         if (!mf_tfu_raster_to_uif(&g_dev, &src, &dst, &tfu)) {
            snprintf(err, err_size, "mip level %u copy for sampling failed (%ux%u, format %u)", l, dst.width,
                     dst.height, mtl);
            mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
            return 0;
         }
         if (tfu.bo_handles[1])
            tfu.bo_pre_nosync_mask |= (1u << 1);
         if (receipts ? !(receipts[l] = mf_iokit_submit_tfu_async(g_kio_used, &tfu))
                      : !g_dev.ops->submit_tfu(g_dev.backend, &tfu)) {
            snprintf(err, err_size, "mip level %u copy for sampling failed (%ux%u, format %u)", l, dst.width,
                     dst.height, mtl);
            mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
            return 0;
         }
      }
      mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
      return 1;
   }
   bool ok = mf_tfu_raster_to_uif(&g_dev, src_l0, dst_l0, &tfu);
   if (ok && receipts)
      ok = (receipts[0] = mf_iokit_submit_tfu_async(g_kio_used, &tfu)) != 0;
   else if (ok)
      ok = g_dev.ops->submit_tfu(g_dev.backend, &tfu);
   if (!ok) {
      snprintf(err, err_size, "texture copy for sampling failed (%ux%u, format %u)", width, height, mtl);
      mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
      return 0;
   }
   mf_perf_record_shadow_tfu(mf_perf_now_ns() - t0);
   return 1;
}
#endif

#if 0 /* Rust traces the source before starting the transfer timer. */
static uint64_t
shadow_tfu_begin(const struct pectin_shadow_copy *copy, const struct mf_surface *source, bool detailed)
{
   if (mf_perf_tracing() && detailed)
      mf_perf_trace("S%u.%u/f%u/%ux%u/l%u/c%u", source->bo->handle, source->offset, copy->format,
                    copy->width, copy->height, copy->levels, (unsigned)source->bo->no_sync);
   return mf_perf_now_ns();
}
#endif

#if 0 /* The Rust compiler uses the shared V3D queue directly. */
static bool
shadow_tfu_sync(const struct mf_bo *source)
{
   return !g_dev.ops->bo_sync || g_dev.ops->bo_sync(g_dev.backend, source);
}

static uint64_t
shadow_tfu_submit(const struct mf_submit_tfu *tfu, bool queued)
{
   return queued ? mf_iokit_submit_tfu_async(g_kio_used, tfu) : g_dev.ops->submit_tfu(g_dev.backend, tfu);
}
#endif

#if 0 /* Rust formats transfer failures before recording elapsed time. */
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

#if 0 /* Rust publishes TFU synchronization and elapsed counters directly. */
static void
shadow_tfu_finish(uint64_t start)
{
   mf_perf_record_shadow_tfu(mf_perf_now_ns() - start);
}

static const struct pectin_tfu_ops shadow_tfu_ops = {
   .begin = shadow_tfu_begin, .sync = shadow_tfu_sync, .record = mfcs_perf_add_sync,
   .submit = shadow_tfu_submit, .report = shadow_tfu_report, .finish = shadow_tfu_finish,
};
#else
static const struct pectin_tfu_ops shadow_tfu_ops = {
   .queue = &rp_queue, .report = shadow_tfu_report,
};
#endif

#endif

#if 0 /* The compute controller releases acquired slots in Rust. */
static void
shadow_ref_release_locked(struct cs_shadow_ref *ref)
{
   if (ref->cache_ent) {
      shadow_cache_unpin_locked(ref->cache_ent);
      ref->cache_ent = NULL;
   } else if (ref->uncached_bo) {
      rp_bo_give_locked(ref->uncached_bo);
      ref->uncached_bo = NULL;
   }
}
#endif

#ifdef PECTIN_COMPILER_COMPARISON
static void
shadow_ref_release_locked(struct cs_shadow_ref *ref)
{
   pectin_test_cache_release(&rp_cache_ops, (struct pectin_shadow_hold){&ref->cache_ent, &ref->uncached_bo});
}
#endif

void
mfcs_invalidate_bo(uint32_t handle)
{
   if (!handle)
      return;
   pthread_mutex_lock(&g_lock);
   shadow_cache_invalidate_locked(handle, 0);
   pthread_mutex_unlock(&g_lock);
}

/* Per-frame breakdown log for measurement runs, off unless the flag file exists: WindowServer polls
 * /private/tmp/pectin_perf_frames every 16 frames; while it exists, every frame appends one line to
 * /private/tmp/pectin_perf_frames.log (truncated when the flag appears, so each run starts empty;
 * at most 20,000 lines per run). Times in microseconds. */
#define PERF_FRAMES_FLAG "/private/tmp/pectin_perf_frames"
#define PERF_FRAMES_LOG  "/private/tmp/pectin_perf_frames.log"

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

#if 0 /* Retain the former frame logger for upstream comparison. */
struct perf_line {
   uint32_t len;
   bool trace_next;
   uint8_t bytes[1536];
};

_Static_assert(sizeof(struct perf_line) == 1544 && offsetof(struct perf_line, bytes) == 5, "perf_line");

void pectin_perf_snapshot(const struct mf_perf_counters *, struct mfcs_perf_frame *);
bool pectin_perf_poll(uint32_t sequence);
bool pectin_perf_recording(bool open, uint32_t lines);
struct perf_line pectin_perf_line(const struct mf_perf_counters *, struct perf_times now, struct perf_times last,
                                  bool same_thread, bool traced, uint32_t lines, uintptr_t (*offset)(uintptr_t));

static uintptr_t
perf_caller_offset(uintptr_t address)
{
   Dl_info di;
   return dladdr((void *)address, &di) && di.dli_fbase ? address - (uintptr_t)di.dli_fbase : address;
}

static void
perf_frames_log(const struct mf_perf_counters *c)
{
   static unsigned polls, lines;
   static int fd = -1;
   static struct perf_times last;
   static pthread_t last_thread;
   if (pectin_perf_poll(polls++)) {
      struct stat st;
      if (stat(PERF_FRAMES_FLAG, &st) == 0) {
         if (fd < 0) {
            fd = open(PERF_FRAMES_LOG, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_CLOEXEC, 0644);
            lines = 0;
            last.wall = 0;
            if (fd >= 0) {
               Dl_info di;
               char hdr[256];
               int n = snprintf(hdr, sizeof(hdr), "# perf_frames pid=%d image=%s base=%p (us; k: n/us(gpu us))\n",
                                (int)getpid(), dladdr((void *)perf_frames_log, &di) && di.dli_fname ? di.dli_fname : "?",
                                dladdr((void *)perf_frames_log, &di) ? di.dli_fbase : NULL);
               if (n > 0 && (size_t)n < sizeof(hdr))
                  (void)write(fd, hdr, (size_t)n);
            }
         }
      } else if (fd >= 0) {
         close(fd);
         fd = -1;
      }
   }
   const bool traced = mf_perf_tracing();
   if (!pectin_perf_recording(fd >= 0, lines)) {
      if (traced) {
         char sink[8];
         mf_perf_set_tracing(false);
         (void)mf_perf_trace_take(sink, sizeof(sink));
      }
      return;
   }
   const uint64_t t = mf_perf_now_ns() / 1000u;
   const uint64_t thr = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) / 1000u;
   struct rusage ru;
   getrusage(RUSAGE_SELF, &ru);
   const uint64_t u = (uint64_t)ru.ru_utime.tv_sec * 1000000u + (uint64_t)ru.ru_utime.tv_usec;
   const uint64_t sy = (uint64_t)ru.ru_stime.tv_sec * 1000000u + (uint64_t)ru.ru_stime.tv_usec;
   const bool same_thread = last.wall && pthread_equal(last_thread, pthread_self());
   const struct perf_times now = { t, thr, u, sy };
   const struct perf_line line = pectin_perf_line(c, now, last, same_thread, traced, lines, perf_caller_offset);
   if (line.len) {
      (void)write(fd, line.bytes, line.len);
      lines++;
   }
   if (traced) {
      /* the events of the traced frame, in order: J<w>x<h>/h<target handle>/d<draws>/L<load>/r<rendered px>:<us>
       * (render job, waited alone), C<kernel>:<us> (compute), T<us> (shadow TFU), F<us> (a wait for mfws work),
       * H<w>x<h>/f<pixel format>/<r: reused, n: new>/k<kept textures>/m<heap MiB> (heap texture),
       * W<textures>/<w>x<h>/<shader> (a wait because the CPU needs the memory), N<shaders>/i<QPU instructions>
       * (a shader pass's draw), G<w>x<h>/c<copies us>:<us> (that pass, run alone) */
      static char tb[8192 + 16];
      size_t tn = mf_perf_trace_take(tb + 6, sizeof(tb) - 7);
      memcpy(tb, "trace ", 6);
      tb[6 + tn] = '\n';
      (void)write(fd, tb, 7 + tn);
   }
   mf_perf_set_tracing(line.trace_next);
   last = now;
   last_thread = pthread_self();
}

void
mfcs_perf_take(struct mfcs_perf_frame *out)
{
   struct mf_perf_counters c;
   mf_perf_take_reset(&c);
   if (PECTIN_GRAPHICS_DIAGNOSTICS)
      perf_frames_log(&c);
   if (out)
      pectin_perf_snapshot(&c, out);
}

#endif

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

#if 0 /* Retain the original client buffer wrappers from 6396074 for upstream comparison. */
static struct mf_bo *
rp_wrap_ex(struct mfrp_pass *ps, uint32_t handle, uint32_t va, uint32_t size, bool no_sync,
           bool no_post_sync, bool shared_read)
{
   if (!ps->wraps || ps->wraps->used == ps->wraps->cap) {
      const uint32_t cap = 128;
      struct rp_chunk *c = calloc(1, sizeof(*c) + cap * sizeof(struct mf_bo));
      if (!c)
         return NULL;
      c->cap = cap;
      c->next = ps->wraps;
      ps->wraps = c;
   }
   /* one wrapper per client BO: the job's BO list stays short */
   for (struct rp_chunk *c = ps->wraps; c; c = c->next)
      for (uint32_t i = 0; i < c->used; i++)
         if (c->bo[i].handle == handle && c->bo[i].offset == va) {   /* (buffers of a heap share its handle) */
            // A target or any unclassified binding wins in either order.
            c->bo[i].shared_read &= shared_read;
            if (!no_sync)
               c->bo[i].no_sync = false;
            if (!no_post_sync)
               c->bo[i].no_post_sync = false;
            if (size && size != ~0u && (c->bo[i].size == ~0u || size > c->bo[i].size))
               c->bo[i].size = size;
            return &c->bo[i];
         }
   struct mf_bo *bo = wrap_bo_ex(&ps->wraps->bo[ps->wraps->used++], handle, va, size, no_sync, no_post_sync);
   bo->shared_read = shared_read;
   return bo;
}

static struct mf_bo *
rp_wrap_buffer(struct mfrp_pass *ps, const struct mfcs_buffer *b, bool read_only)
{
   struct mf_bo *bo = rp_wrap_ex(ps, b->handle, b->va, ~0u, false, false, b->owned_bo && read_only);
   if (bo) bo->binning = true;
   if (bo && b->surface_id) bo->surface_id = b->surface_id;
   return bo;
}
#endif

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

#ifdef PECTIN_COMPILER_COMPARISON
static struct mf_bo *
rp_wrap_ex(struct mfrp_pass *ps, uint32_t handle, uint32_t va, uint32_t size, bool no_sync,
           bool no_post_sync, bool shared_read)
{
   const struct pectin_access access = {handle, va, 0, shared_read};
   return pectin_test_wrap(rp_wrappers(ps), access, size, no_sync, no_post_sync);
}

static struct mf_bo *
rp_wrap_buffer(struct mfrp_pass *ps, const struct mfcs_buffer *b, bool read_only)
{
   return pectin_test_wrap_buffer(rp_wrappers(ps), b, read_only);
}
#endif

#if 0 /* Retain the previous upload planner for upstream comparison. */
/* 'size' bytes of upload memory: BO + offset + CPU pointer */
static void *
rp_alloc(struct mfrp_pass *ps, uint32_t size, struct mf_bo **bo, uint32_t *off)
{
   _Static_assert(ARRAY_SIZE(ps->arena) == 64, "Rust upload arena limit");
   const uint32_t capacity = ps->narena ? ps->arena[ps->narena - 1]->size : 0;
   const struct pectin_upload plan = pectin_pass_upload(ps->narena, ps->arena_used, capacity, size);
   if (!plan.accepted)
      return NULL;
   if (plan.allocate) {
      struct mf_bo *b = rp_bo_take_locked(plan.allocate, true, "mfrp_upload");
      if (!b || !b->map)
         return NULL;
      ps->arena[ps->narena++] = b;
   }
   *bo = ps->arena[ps->narena - 1];
   *off = plan.offset;
   ps->arena_used = plan.end;
   mf_bo_wrote(*bo, ps->arena_used);
   void *p = (uint8_t *)(*bo)->map + *off;
   memset(p, 0, plan.end - plan.offset);
   return p;
}
#endif

#if 0 /* The Rust controller returns scratch, shadow and upload buffers in order. */
static void
rp_release_shadows_locked(struct mfrp_pass *ps)
{
   for (uint32_t i = 0; i < ps->nshadow; i++) {
      if (ps->shadow[i].cache_ent) {
         shadow_cache_unpin_locked(ps->shadow[i].cache_ent);
         ps->shadow[i].cache_ent = NULL;
      } else {
         rp_bo_give_locked(ps->shadow[i].dst.bo);
      }
   }
   ps->nshadow = ps->nshadow_copied = 0;
}

static void
rp_pass_free_locked(struct mfrp_pass *ps)
{
   mf_job_destroy(&ps->job);
   for (unsigned i = 0; i < ARRAY_SIZE(ps->vis_bo); ++i)
      if (ps->vis_bo[i])
         mf_bo_destroy(&g_dev, ps->vis_bo[i]);
   free(ps->vis_mode);
   for (unsigned i = 0; i < 2; ++i)
      if (ps->zs_scratch[i])
         rp_bo_give_locked(ps->zs_scratch[i]);
   rp_release_shadows_locked(ps);
   if (ps->pool)
      rp_pool_put(ps->pool);
   for (uint32_t i = 0; i < ps->narena; i++)
      rp_bo_give_locked(ps->arena[i]);
   for (struct rp_chunk *c = ps->wraps, *n; c; c = n) {
      n = c->next;
      free(c);
   }
   free(ps);
}
#endif

static struct pectin_pass_buffers
rp_release_start(void *data)
{
   struct mfrp_pass *ps = data;
#if 0 /* Rust releases the job and visibility allocations before scratch. */
   mf_job_destroy(&ps->job);
   for (unsigned i = 0; i < ARRAY_SIZE(ps->vis_bo); ++i)
      if (ps->vis_bo[i])
         mf_bo_destroy(&g_dev, ps->vis_bo[i]);
   free(ps->vis_mode);
   return (struct pectin_pass_buffers){{ps->zs_scratch[0], ps->zs_scratch[1]}, ps->arena, ps->narena};
#else
   _Static_assert(ARRAY_SIZE(ps->vis_bo) == 32 && RP_MAX_POOLS == 16, "Rust pass release tables");
   return (struct pectin_pass_buffers){
      .scratch = {ps->zs_scratch[0], ps->zs_scratch[1]}, .arena = ps->arena, .count = ps->narena,
      .job = &ps->job, .visibility = ps->vis_bo, .modes = ps->vis_mode, .pool = ps->pool, .wrappers = ps->wraps,
   };
#endif
}

#if 0 /* Rust releases the live prefix before resetting both cursors. */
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
#endif
static struct pectin_pass_shadows
rp_pass_shadows(void *data)
{
   struct mfrp_pass *ps = data;
   return (struct pectin_pass_shadows){ps->shadow, &ps->nshadow, &ps->nshadow_copied};
}

#if 0 /* Rust returns the pool, then frees wrapper chunks and the pass. */
static void
rp_release_pool(void *data)
{
   const struct mfrp_pass *ps = data;
   if (ps->pool)
      rp_pool_put(ps->pool);
}

static void
rp_release_finish(void *data)
{
   struct mfrp_pass *ps = data;
   for (struct rp_chunk *c = ps->wraps, *n; c; c = n) {
      n = c->next;
      free(c);
   }
   free(ps);
}

#endif

static const struct pectin_pass_storage rp_storage_ops = {
   .cache = &rp_cache_ops, .start = rp_release_start, .shadows = rp_pass_shadows,
   .pools = g_rp_pools, .busy = g_rp_pool_busy,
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
#if 0 /* Rust selects the damage rectangle for submission and retirement. */
static void
rp_mark_store(const struct mfrp_pass *ps, bool ok)
{
   const struct mfrp_output *out = &ps->output;
   if (!out->mark) return;
   const struct mf_rt_target *rt = &ps->job.rt[0];
   const struct mf_surface *s = &rt->surf;
   struct mf_rect r = {0};
   if (ok && !ps->failed && s->bo && pectin_partial_store((struct pectin_pass_store){
          .job = rp_job_shape(ps), .handle = s->bo->handle, .offset = s->offset, .stride = s->stride,
          .width = s->width, .height = s->height, .pass_width = ps->width, .pass_height = ps->height,
          .output_handle = out->handle, .output_pitch = out->pitch,
          .output_width = out->width, .output_height = out->height,
          .store = rt->store, .load = rt->load == MF_LOAD_LOAD, .resolve = rt->resolve.bo != NULL,
          .raster = s->tiling == MF_TILING_RASTER,
       }))
      r = ps->job.store_bounds;
   out->mark(out->sid, out->width, out->height, r.x0, r.y0, r.x1, r.y1);
}
#endif

#if 0 /* Rust checks the output and marks the store from one locked view. */
static bool
rp_tracks_output(const struct mfrp_output *output)
{
#ifdef PECTIN_COMPILER_COMPARISON
   return output->mark != NULL;
#else
   return output->damage != NULL;
#endif
}

static bool
rp_store_state(void *data, struct pectin_pass_store *store)
{
   const struct mfrp_pass *ps = data;
   const struct mfrp_output *out = &ps->output;
   const struct mf_rt_target *rt = &ps->job.rt[0];
   const struct mf_surface *s = &rt->surf;
   if (!rp_tracks_output(out) || ps->failed || !s->bo)
      return false;
   *store = (struct pectin_pass_store){
      .job = rp_job_shape(ps), .handle = s->bo->handle, .offset = s->offset, .stride = s->stride,
      .width = s->width, .height = s->height, .pass_width = ps->width, .pass_height = ps->height,
      .output_handle = out->handle, .output_pitch = out->pitch,
      .output_width = out->width, .output_height = out->height,
      .store = rt->store, .load = rt->load == MF_LOAD_LOAD, .resolve = rt->resolve.bo != NULL,
      .raster = s->tiling == MF_TILING_RASTER,
   };
   return true;
}

#ifdef PECTIN_COMPILER_COMPARISON
static void
rp_mark_output(void *data, bool partial)
{
   const struct mfrp_pass *ps = data;
   const struct mfrp_output *out = &ps->output;
   if (!out->mark) return;
   const struct mf_rect r = partial ? ps->job.store_bounds : (struct mf_rect){0};
   out->mark(out->sid, out->width, out->height, r.x0, r.y0, r.x1, r.y1);
}
#else
static struct pectin_damage
rp_mark_output(void *data)
{
   const struct mfrp_pass *ps = data;
   const struct mfrp_output *out = &ps->output;
   return (struct pectin_damage){out->damage, &ps->job.store_bounds, out->sid, out->width, out->height};
}
#endif
#endif

static struct pectin_damage
rp_damage(void *data)
{
   const struct mfrp_pass *ps = data;
   return (struct pectin_damage){
      .job = rp_job_shape(ps), .failed = ps->failed, .width = ps->width, .height = ps->height,
      .output = &ps->output, .bounds = &ps->job.store_bounds, .target = &ps->job.rt[0],
   };
}

#if 0 /* The Rust queue owns the corresponding wait. */
static bool
rp_wait_copy(uint64_t sequence)
{
   return mf_iokit_wait_seqno(g_kio_used, sequence);
}
#endif

#if 0 /* Rust retains the full copy walk, including failure cleanup. */
/* Check every queued copy even after a failed transfer. */
static bool
rp_copies_ok(struct mfrp_pass *ps)
{
   bool ok = true;
   for (uint32_t i = 0; i < ps->nshadow_copied; i++) {
      struct rp_shadow *sh = &ps->shadow[i];
      ok &= pectin_complete_copies(sh->receipts, sh->levels, sh->handle, rp_wait_copy,
                                   shadow_cache_invalidate_locked);
   }
   return ok;
}
#endif

#if 0 /* Rust reads the receipt arrays from the completed prefix. */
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
#endif
#ifdef PECTIN_COMPILER_COMPARISON
static int (*g_call_job)(const void *surface, struct mf_job *part, uint64_t *receipt);
static void (*g_submit_jobs)(void);

void
mfrp_set_shared_jobs(int (*call)(const void *surface, struct mf_job *part, uint64_t *receipt), void (*submit)(void))
{
   pthread_mutex_lock(&g_lock);
   g_call_job = call;
   g_submit_jobs = submit;
   pthread_mutex_unlock(&g_lock);
}
#endif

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
#ifdef PECTIN_COMPILER_COMPARISON
   case RP_RETIRE_SUBMIT:
      g_submit_jobs();
      break;
#endif
#if 0 /* The Rust queue finishes the submitted descriptor after acquiring its receipt. */
   case RP_RETIRE_RENDER: return mf_iokit_finish_cl(g_kio_used, &ps->submitted, value, ps->post_sync);
#endif
#if 0 /* Rust invalidates failed renders before reporting the ticket fault. */
   case RP_RETIRE_INVALIDATE:
      for (uint32_t i = 0; i < ps->nrt; i++)
         if (ps->rts[i].surf.bo) shadow_cache_invalidate_locked(ps->rts[i].surf.bo->handle, ps->output.sid);
      break;
#endif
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

#if 0 /* Dequeue precedes release in the Rust pending controller. */
static void
rp_retire_locked(void)
{
   struct mfrp_pass *ps = in_flight[0];
   pectin_retire_pass(ps, rp_retire_step);
   rp_pass_free_locked(ps);
}
#endif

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

#if 0 /* Rust compares the queued wrappers before any job retires. */
static bool
rp_pending_conflicts(uint32_t index, struct pectin_access access)
{
   for (const struct rp_chunk *c = in_flight[index]->wraps; c; c = c->next)
      if (pectin_conflicts(access, c->bo, c->used))
         return true;
   return false;
}
#endif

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
#if 0 /* Rust gathers bound color handles before the first invalidation. */
   struct pectin_cache_targets targets = {.sid = ps->output.sid};
   _Static_assert(ARRAY_SIZE(ps->rts) == ARRAY_SIZE(targets.handles), "render color slots");
   for (uint32_t i = 0; i < ps->nrt; i++) {
      if (ps->rts[i].surf.bo) {
         targets.handles[i] = ps->rts[i].surf.bo->handle;
         targets.bound |= 1u << i;
      }
   }
   return targets;
#else
   return (struct pectin_cache_targets){&ps->rts, ps->nrt, ps->output.sid};
#endif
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
   .queue = &rp_queue, .targets = rp_cache_targets,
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

#if 0 /* Rust combines Metal target mapping and V3D sample resolution. */
int
mfrp_format_resolves(uint32_t pixel_format)
{
   bool ok;
   const enum mf_format f = rp_rt_format(pixel_format, &ok);
   return ok && mf_format_tlb_resolvable(f);
}
#endif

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

#if 0 /* Rust provides both pitch queries directly. */
uint32_t
mfrp_zs_pitch(uint32_t width, uint32_t height)
{
   return pectin_pass_pitch(width, height, true);
}

uint32_t
mfrp_s8_pitch(uint32_t width, uint32_t height)
{
   return pectin_pass_pitch(width, height, false);
}

#endif

void
mfrp_s8_move(void *image, uint32_t width, uint32_t height, uint32_t x, uint32_t y, uint32_t w, uint32_t h,
             void *rows, uint32_t pitch, int load)
{
#if 0 /* Rust supplies the UIF geometry for the Mesa copy. */
   struct mf_surface s;
   mf_surface_init_uif(&s, NULL, 0, width, height, MF_FORMAT_S8);
   const enum v3d_tiling_mode tiling = s.tiling == MF_TILING_UIF_XOR ? V3D_TILING_UIF_XOR : V3D_TILING_UIF_NO_XOR;
   const uint32_t padded = s.padded_height_ub * 2 * v3d_utile_height(1);
#else
   const struct pectin_stencil_layout s = pectin_stencil_layout(width, height);
   const enum v3d_tiling_mode tiling = s.use_xor ? V3D_TILING_UIF_XOR : V3D_TILING_UIF_NO_XOR;
   const uint32_t padded = s.padded;
#endif
   const struct pipe_box box = { .x = x, .y = y, .width = w, .height = h, .depth = 1 };
   if (load)
      v3d_load_tiled_image(rows, pitch, image, s.stride, tiling, 1, padded, &box);
   else
      v3d_store_tiled_image(image, s.stride, rows, pitch, tiling, 1, padded, &box);
}

#if 0 /* The completion adapter selects stored, non-scratch aspects. */
static void
rp_zs_invalidate(const struct mfrp_pass *ps)
{
   const struct mf_zs_target *zs = ps->job.zs;
   const uint8_t store = zs[0].store | (zs[1].store << 1);
   const uint8_t scratch = (ps->zs_scratch[0] != NULL) | ((ps->zs_scratch[1] != NULL) << 1);
   const uint8_t invalidate = pectin_invalidate_aspects(store, scratch, zs[0].surf.bo == zs[1].surf.bo);
   for (unsigned i = 0; i < 2; ++i)
      if (invalidate & (1u << i))
         shadow_cache_invalidate_locked(zs[i].surf.bo->handle, 0);
}
#endif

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

#if 0 /* Rust starts both the first and subsequent jobs. */
/* Start the pass's next V3D job. The first job applies the pass's load
 * actions; later ones continue from what the previous job stored. */
static bool
rp_job_begin_targets(struct mfrp_pass *ps, bool all_load, const struct mf_rt_target *rts)
{
   if (!mf_job_begin_targets_layers(&g_dev, &ps->job, ps->pool, rts, ps->nrt, ps->width, ps->height, ps->samples,
                                    ps->layers))
      return false;
   ps->job.render_bbox_only = all_load;
   if (ps->zs_on)
      mf_job_set_zs_targets(&ps->job, ps->zs, ps->zs_fmt, ps->zs_clear_depth, ps->zs_clear_stencil);
   ps->njobs++;
   return !ps->job.failed;
}

/* Retain the original job starter from 08b9dd6 for upstream comparison. */
static bool
rp_job_begin(struct mfrp_pass *ps, bool all_load)
{
   struct mf_rt_target rts[MFRP_MAX_RTS];
   memcpy(rts, ps->rts, sizeof(rts));
   if (ps->njobs)
      for (uint32_t i = 0; i < ps->nrt; i++)
         if (rts[i].surf.bo)
            rts[i].load = MF_LOAD_LOAD;
   if (!mf_job_begin_targets_layers(&g_dev, &ps->job, ps->pool, rts, ps->nrt, ps->width, ps->height, ps->samples,
                                    ps->layers))
      return false;
   ps->job.render_bbox_only = all_load;
   if (ps->zs_on)
      mf_job_set_zs_targets(&ps->job, ps->zs, ps->zs_fmt, ps->zs_clear_depth, ps->zs_clear_stencil);
   ps->njobs++;
   return !ps->job.failed;
}
#endif

struct rp_completion {
   struct mfrp_pass *pass;
   enum mf_rp_end reason;
   char *err;
   size_t err_size;
   struct mf_submit_cl commands;
#if 0 /* Rust owns job completion and timing under the compiler lock. */
   uint64_t start;
   uint32_t draws, bos;
#else
   uint32_t draws, bos;
#endif
   const struct mfcs_texture *root;
   uint64_t next_gen, *gpu_us;
#if 0 /* Rust owns job completion and timing under the compiler lock. */
#if PECTIN_GRAPHICS_DIAGNOSTICS
   bool traced;
   uint64_t submit_start, copy_time;
#endif
#endif
};

static const struct pectin_completion_ops rp_completion_ops;

#if 0 /* The completion adapter handles queue eligibility and copies. */
/* The pass's jobs and copies can go into the kernel's queue without waiting for them. */
static bool
rp_queues(const struct mfrp_pass *ps)
{
   return pectin_pass_queues(ps->ticket != NULL, g_kio_used && g_kio_used->queued_compute);
}

struct rp_copy_job {
   struct mfrp_pass *pass;
   char *err;
   size_t err_size;
};

static uint32_t
rp_copy_step(void *data, uint8_t step, uint32_t index, uint32_t value)
{
   struct rp_copy_job *job = data;
   struct mfrp_pass *ps = job->pass;
   struct rp_shadow *sh = &ps->shadow[ps->nshadow_copied];
   switch (step) {
   case RP_COPY_NEEDED: return sh->needs_copy;
   case RP_COPY_DESTINATION: return sh->dst.bo->handle;
   case RP_COPY_PENDING: return in_flight_count;
   case RP_COPY_READER_COUNT: {
      const struct mfrp_pass *prior = in_flight[index];
      return __atomic_load_n(&prior->receipt, __ATOMIC_ACQUIRE) ? 0 : prior->nshadow;
   }
   case RP_COPY_READER_DESTINATION: return in_flight[index]->shadow[value].dst.bo->handle;
   case RP_COPY_SUBMIT_READER:
      (void)pectin_pass_receipt(in_flight[index], rp_retire_step);
      break;
   case RP_COPY_QUEUES: return rp_queues(ps);
   case RP_COPY_DESTINATION_CLEAN: return sh->dst.bo->no_sync;
   case RP_COPY_SOURCE_CLEAN: return sh->src.bo->no_sync;
   case RP_COPY_WAIT:
      rp_wait_storage_locked((struct pectin_access){sh->handle, sh->src.bo->offset, sh->src.bo->surface_id,
                                                    sh->src.bo->shared_read});
      break;
   case RP_COPY_LEVELS: return sh->levels;
   case RP_COPY_DIRTY: return sh->cache_ent ? sh->cache_ent->dirty_levels : 0;
   case RP_COPY_FILL:
      return tfu_fill_shadow_locked(&sh->src, &sh->dst, sh->levels, value, sh->level_offset, sh->level_pitch,
                                    &sh->mt, sh->width, sh->height, sh->mtl, index ? sh->receipts : NULL,
                                    job->err, job->err_size);
   case RP_COPY_PUBLISH:
      sh->needs_copy = false;
      if (sh->cache_ent)
         pectin_shadow_finish(sh->cache_ent, true, value);
      break;
   case RP_COPY_ADVANCE:
      ps->nshadow_copied++;
      break;
   default: abort();
   }
   return 0;
}
#endif

#if 0 /* Rust borrows surfaces, levels and receipt slots from the pass. */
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

#if 0 /* Rust skips the views of a reader with a published receipt. */
static void *
rp_copy_reader(uint32_t index, uint32_t *views)
{
   struct mfrp_pass *prior = in_flight[index];
   *views = __atomic_load_n(&prior->receipt, __ATOMIC_ACQUIRE) ? 0 : prior->nshadow;
   return prior;
}
#endif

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
   .access = rp_copy_access, .copy = rp_copy_inputs, .queue = &rp_queue,
};
#endif
static struct pectin_copy_status
rp_copy_status(void *data)
{
   const struct mfrp_pass *ps = data;
   return (struct pectin_copy_status){
      .pending = in_flight_count, .ticket = ps->ticket != NULL,
      .queued_compute = g_kio_used && g_kio_used->queued_compute,
   };
}

static struct pectin_copy_reader
rp_copy_reader(uint32_t index)
{
   struct mfrp_pass *prior = in_flight[index];
   const uint64_t receipt = __atomic_load_n(&prior->receipt, __ATOMIC_ACQUIRE);
   return (struct pectin_copy_reader){prior, receipt, &prior->nshadow, prior->shadow};
}

#ifdef PECTIN_COMPILER_COMPARISON
/* Fill the shadow copies the job about to run samples (TFU, raster -> UIF). */
static int
rp_copy_shadows(struct mfrp_pass *ps, char *err, size_t err_size)
{
   struct rp_completion job = {.pass = ps, .err = err, .err_size = err_size};
   return pectin_test_copy_shadows(&job, &rp_completion_ops);
}
#endif

#if 0 /* Rust reads active views from each job's shadow table. */
/* Lend the active views without exposing native surfaces or buffer pointers.
 * A split may release all of them before actual texture binding. */
static void
rp_job_views(const struct mfrp_pass *ps, struct pectin_job_view copies[32], bool with_format)
{
   _Static_assert(RP_MAX_SHADOWS == 32, "render texture view capacity");
   for (uint32_t i = 0; i < ps->nshadow; i++) {
      const struct rp_shadow *sh = &ps->shadow[i];
      copies[i] = (struct pectin_job_view){
         sh->handle, sh->offset, sh->pitch, sh->width, sh->height, with_format ? sh->dst.format : 0, sh->levels,
      };
   }
}
#endif

#if 0 /* Retain the original pre-split budget for upstream comparison. */
static uint32_t
rp_new_shadow_bos(const struct mfrp_pass *ps, const struct mfrp_draw_state *st, const struct rp_variant *v)
{
   uint32_t n = 0;
   for (uint32_t u = 0; u < v->nunits; u++) {
      const struct mfcs_texture *bt = &st->fs.textures[v->units[u].tex];
      bool have = false;
      for (uint32_t i = 0; i < ps->nshadow && !have; i++) {
         const struct rp_shadow *sh = &ps->shadow[i];
         have = sh->handle == bt->handle && sh->offset == bt->offset && sh->pitch == bt->pitch &&
                sh->width == bt->width && sh->height == bt->height && sh->levels == (bt->levels > 1 ? bt->levels : 1);
      }
      n += !have;
   }
   return n;
}
#endif

#if 0 /* Rust associates the output with the first matching attachment. */
void
mfrp_track_output(struct mfrp_pass *ps, struct mfrp_output output)
{
   ps->output = output;
   if (ps->nrt && ps->rts[0].surf.bo && ps->rts[0].surf.bo->handle == output.handle)
      ps->rts[0].surf.bo->surface_id = output.sid;
}
#endif

void
mfrp_track_output(struct mfrp_pass *ps, struct mfrp_output output)
{
   pectin_track_output(&ps->output, output, ps->nrt, &ps->rts[0].surf.bo);
}

#if 0 /* Original IOKit callbacks, retained for comparison. */
static bool
rp_wait_writer(uint32_t handle)
{
   return mf_iokit_wait_writer(g_kio_used, handle);
}

/* Another encoder can submit between draws. Recheck all client allocations
 * before each store, including intermediate jobs submitted before pass_end. */
static bool
rp_wait_inputs(const struct mfrp_pass *ps)
{
   for (const struct rp_chunk *c = ps->wraps; c && g_kio_used; c = c->next)
      if (!pectin_wait_inputs(c->bo, c->used, rp_wait_storage_locked, rp_wait_writer))
         return false;
   return true;
}

#endif

#if 0 /* Rust plans each chunk and checks the tracked output. */
static bool
rp_wait_inputs(const struct mfrp_pass *ps)
{
   /* Waiting can retire older passes. This pass's bindings are immutable. */
   struct pectin_input_wait waits[RP_CHUNK_CAPACITY];
   for (const struct rp_chunk *c = ps->wraps; c && g_kio_used; c = c->next) {
      const uint32_t count = pectin_input_waits(c->bo, c->used, waits);
      for (uint32_t i = 0; i < count; i++) {
         rp_wait_storage_locked(waits[i].access);
         if (waits[i].writer && !mf_iokit_wait_writer(g_kio_used, waits[i].access.handle))
            return false;
      }
   }
   return true;
}

/* Whether the pass can be on its way while the CPU goes on. */
static bool
rp_can_queue(const struct mfrp_pass *ps)
{
   const struct mf_bo *target = ps->job.rt[0].surf.bo;
   const bool tracked = ps->output.mark != NULL;
   const bool check = tracked && target && ps->output.sid;
   return pectin_job_can_queue(rp_job_shape(ps), rp_queues(ps), tracked, ps->output.sid, ps->output.handle,
                               check ? target->surface_id : 0, check ? target->handle : 0);
}
#endif

#if 0 /* The Rust queue owns the corresponding wait. */
static bool
rp_wait_input(struct pectin_input_wait input)
{
   return mf_iokit_wait_writer(g_kio_used, input.access.handle);
}
#endif

static struct pectin_share
rp_share_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_share){
      .surface = ps->share, .writes_memory = ps->writes_memory, .failed = ps->failed,
#ifdef PECTIN_COMPILER_COMPARISON
      .callback = g_call_job != NULL,
#endif
   };
}

#if 0 /* Rust matches a tracked output to the current job target. */
static struct pectin_queue
rp_queue_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   const struct mf_bo *target = ps->job.rt[0].surf.bo;
   const bool tracked = rp_tracks_output(&ps->output);
   const bool check = tracked && target && ps->output.sid;
   return (struct pectin_queue){
      .job = rp_job_shape(ps), .sid = ps->output.sid, .handle = ps->output.handle,
      .target_sid = check ? target->surface_id : 0, .target_handle = check ? target->handle : 0,
      .tracked = tracked, .ticket = ps->ticket != NULL, .queued_compute = g_kio_used && g_kio_used->queued_compute,
   };
}
#endif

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
      .jobs = &ps->njobs, .error = job->err, .size = job->err_size,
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
#if 0 /* Rust owns job completion and timing under the compiler lock. */
/* Keep the native timestamp queries adjacent to the operations they time. */
static bool
rp_trace_submission(void *data)
{
   struct rp_completion *job = data;
   job->traced = mf_perf_tracing();
   job->submit_start = mf_perf_now_ns();
   return job->traced;
}

static void
rp_trace_copy_start(void *data)
{
   struct rp_completion *job = data;
   job->submit_start = mf_perf_now_ns();
}

static void
rp_trace_copy_end(void *data, bool ok)
{
   struct rp_completion *job = data;
   if (!ok) __atomic_store_n(&job->pass->ticket->failed, 1, __ATOMIC_RELEASE);
   job->copy_time = mf_perf_now_ns() - job->submit_start;
   job->submit_start += job->copy_time;
}

static const struct pectin_submit_trace rp_submit_trace = {
   .begin = rp_trace_submission, .start = rp_trace_copy_start, .end = rp_trace_copy_end,
};
#else
static void
rp_fail_ticket(void *data)
{
   const struct rp_completion *job = data;
   __atomic_store_n(&job->pass->ticket->failed, 1, __ATOMIC_RELEASE);
}

#if 0 /* The Rust queue owns the corresponding wait. */
static void
rp_wait_submission(void *data)
{
   const struct rp_completion *job = data;
   mf_iokit_wait_seqno(g_kio_used, job->pass->receipt);
}

static void
rp_trace_submission(void *data, uint64_t copies, uint64_t elapsed)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   mf_perf_trace("G%ux%u/c%llu:%llu", ps->width, ps->height, (unsigned long long)copies, (unsigned long long)elapsed);
}

static const struct pectin_submit_trace rp_submit_trace = {
   .fail = rp_fail_ticket, .report = rp_trace_submission,
};
#endif
#endif
#endif

#if 0 /* The Rust compiler uses the shared V3D queue directly. */
static bool
rp_submit_async(struct rp_completion *job)
{
   struct mfrp_pass *ps = job->pass;
#if 0 /* The pending controller brackets copies with the native timers. */
   /* A traced pass runs alone, so that its copies and its job can be timed apart. */
   const bool traced = mf_perf_tracing();
   uint64_t start = mf_perf_now_ns(), copies = 0;
   if (traced) {
      rp_drain_locked();
      start = mf_perf_now_ns();
      if (!rp_copies_ok(ps)) __atomic_store_n(&ps->ticket->failed, 1, __ATOMIC_RELEASE);
      copies = mf_perf_now_ns() - start;
      start += copies;
   }
#endif
   ps->receipt = mf_iokit_submit_cl_async(g_kio_used, &job->commands, &ps->post_sync);
   if (!ps->receipt)
      return false;
   return true;
}

static void
rp_note_write(void *data, uint32_t handle)
{
   const struct rp_completion *job = data;
   mf_iokit_note_write(handle, job->pass->receipt);
}
#endif

static void
rp_publish_submission(void *data)
{
   const struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
#if 0 /* Original IOKit callback. */
   for (const struct rp_chunk *c = ps->wraps; c; c = c->next)
      pectin_note_writes(c->bo, c->used, ps->receipt, mf_iokit_note_write);
#elif 0 /* The Rust submission adapter publishes each wrapper chunk. */
   uint32_t handles[RP_CHUNK_CAPACITY];
   for (const struct rp_chunk *c = ps->wraps; c; c = c->next) {
      const uint32_t count = pectin_write_handles(c->bo, c->used, handles);
      for (uint32_t i = 0; i < count; i++)
         mf_iokit_note_write(handles[i], ps->receipt);
   }
#endif
   ps->submitted = job->commands;
   rp_in_flight(ps);
#if PECTIN_GRAPHICS_DIAGNOSTICS
   if (g_log) logf_("mfrp: submitted with %u pending renders", (unsigned)in_flight_count);
#endif
#if 0 /* Rust owns job completion and timing under the compiler lock. */
#if PECTIN_GRAPHICS_DIAGNOSTICS
   if (job->traced) {
      const uint64_t copies = job->copy_time, start = job->submit_start;
      mf_iokit_wait_seqno(g_kio_used, ps->receipt);
      mf_perf_trace("G%ux%u/c%llu:%llu", ps->width, ps->height, (unsigned long long)(copies / 1000u),
                    (unsigned long long)((mf_perf_now_ns() - start) / 1000u));
   }
#endif
#endif
}

#ifdef PECTIN_COMPILER_COMPARISON
static bool
rp_submit_step(void *data, uint8_t step)
{
   struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   switch (step) {
   case RP_FLUSH_EARLIER:
      if (ps->share && g_submit_jobs)
         g_submit_jobs();
      return true;
   case RP_JOIN:
      if (!g_call_job(ps->share, &ps->job, &ps->receipt))
         return false;
      ps->shared = true;
      return true;
   case RP_TRACK_SHARED:
      rp_in_flight(ps);
      return true;
#if 0 /* The Rust queue submits and publishes each writer directly. */
   case RP_SUBMIT_ASYNC: return rp_submit_async(job);
   case RP_SUBMIT_SYNC: return g_dev.ops->submit_cl(g_dev.backend, &job->commands);
#endif
   default: abort();
   }
}
#endif

#if 0 /* Sharing and submission now use the same locked Rust controller. */
/* The pass's draws become part of the compositor's job on the same surface. */
static bool
rp_share(struct mfrp_pass *ps)
{
   if (!pectin_job_can_share(ps->share != NULL, g_call_job != NULL, ps->writes_memory, ps->failed))
      return false;
   struct rp_submission submission = {ps, NULL};
   return pectin_submit_pass(true, &submission, rp_submit_step);
}
#endif

#ifdef PECTIN_COMPILER_COMPARISON
static bool
rp_submit_render(struct mfrp_pass *ps, struct mf_submit_cl *sub)
{
   struct rp_completion job = {.pass = ps, .commands = *sub};
   return pectin_test_submit_render(&job, &rp_completion_ops);
}
#endif

void
mfrp_pass_set_prepare_split(struct mfrp_pass *ps, void (*prepare)(void *), void *ctx)
{
   ps->prepare_split = prepare;
   ps->prepare_ctx = ctx;
}

#if 0 /* Rust preserves the selected aspects and colors for each split. */
static bool
rp_allocate_aspect(void *data, uint32_t index, uint32_t best, const struct pectin_pass_target *layout,
                   struct mf_surface *surface)
{
   const struct rp_completion *job = data;
   struct mf_bo **scratch = job->pass->zs_scratch;
   scratch[index] = rp_bo_acquire_locked(layout->bytes, false, "mfrp_zs", best);
   if (!scratch[index])
      return false;
   mf_surface_init_uif(surface, scratch[index], 0, layout->width, layout->height, layout->format);
   return true;
}

static bool
rp_preserve_targets(struct mfrp_pass *ps, char *err, size_t err_size)
{
   if (ps->zs_on) {
      const struct pectin_pass plan = {
         .width = ps->width, .height = ps->height, .samples = ps->samples, .layers = ps->layers,
         .zs_format = ps->zs_fmt, .has_depth = ps->has_depth, .has_stencil = ps->has_stencil, .zs_on = true,
      };
      struct mf_zs_target intermediate[2] = {0};
      if (!pectin_job_preserve_aspects(&plan, ps->zs, intermediate, ps->zs_scratch, rp_allocate_aspect)) {
         snprintf(err, err_size, "out of GPU memory for depth/stencil between jobs (%ux%u)", ps->width, ps->height);
         return false;
      }
      mf_job_set_zs_targets(&ps->job, intermediate, ps->zs_fmt, ps->zs_clear_depth, ps->zs_clear_stencil);
   }
   pectin_job_preserve_colors(ps->job.rt, ps->job.nrt);
   return true;
}
#endif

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

#if 0 /* Rust attaches the intermediate aspects before ending the job. */
static void
rp_install_aspects(void *data, const struct mf_zs_target *intermediate)
{
   const struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   if (!intermediate) {
      snprintf(job->err, job->err_size, "out of GPU memory for depth/stencil between jobs (%ux%u)", ps->width, ps->height);
      return;
   }
   mf_job_set_zs_targets(&ps->job, intermediate, ps->zs_fmt, ps->zs_clear_depth, ps->zs_clear_stencil);
}
#endif

#ifdef PECTIN_COMPILER_COMPARISON
/* Called with g_lock held, before the next draw makes its texture copies. */
static int
rp_split(struct mfrp_pass *ps, enum mf_rp_end reason, char *err, size_t err_size)
{
   struct rp_completion job = {.pass = ps, .reason = reason, .err = err, .err_size = err_size};
   return pectin_test_split(ps->prepare_split != NULL, &job, &rp_completion_ops);
}
#endif

struct rp_begin {
   const struct mfrp_pass_desc *desc;
   struct mfrp_pass *pass;
   struct mf_rt_target targets[MFRP_MAX_RTS];
};

/* A successful allocation transfers the locked pass to the Rust starter. */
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

#if 0 /* Retain the earlier native attachment binding for comparison. */
static bool
rp_begin_bind(void *data, uint8_t kind, uint32_t index, const struct mfrp_attachment *a,
              const struct pectin_pass_target *target)
{
   struct rp_begin *begin = data;
   struct mfrp_pass *ps = begin->pass;
   struct mf_bo *bo;
   if (kind == RP_BEGIN_RESOLVE)
      bo = rp_wrap_ex(ps, a->resolve_handle, a->resolve_va, target->bytes,
                      a->resolve_gpu_clean, a->resolve_no_post_sync, false);
   else
      bo = rp_wrap_ex(ps, a->handle, a->va, target->bytes, a->gpu_clean, a->no_post_sync, false);
   if (!bo)
      return false;

   if (kind == RP_BEGIN_DEPTH || kind == RP_BEGIN_STENCIL) {
      struct mf_zs_target *t = &ps->zs[index];
      if (kind == RP_BEGIN_STENCIL)
         mf_surface_init_uif(&t->surf, bo, target->offset, target->width, target->height, target->format);
      else
         mf_surface_init_raster(&t->surf, bo, target->offset, target->width, target->height, target->pitch, target->format);
      t->load = target->load;
      t->store = target->store;
      t->layer_stride = target->layer_stride;
      return true;
   }

   struct mf_rt_target *rt = &begin->targets[index];
   struct mf_surface *surface = kind == RP_BEGIN_RESOLVE ? &ps->resolve_surf[index] : &rt->surf;
   mf_surface_init_raster(surface, bo, target->offset, target->width, target->height, target->pitch, target->format);
   if (kind == RP_BEGIN_RESOLVE) {
      if (target->store)
         rt->resolve = *surface;
   } else {
      rt->layer_stride = target->layer_stride;
      rt->load = target->load;
      rt->store = target->store;
      for (unsigned c = 0; c < 4; ++c)
         rt->clear[c] = a->clear[c];
   }
   return true;
}
#endif

static struct pectin_pool_snapshot
rp_begin_snapshot(void *data)
{
   const struct rp_begin *begin = data;
   begin->pass->width = begin->desc->width;
   begin->pass->height = begin->desc->height;
   return rp_pool_snapshot();
}

#if 0 /* The Rust pass starter reserves a pool and owns the full job sequence. */
static void
rp_begin_pool(void *data, uint32_t nrt, struct mf_job_pool *pool)
{
   struct rp_begin *begin = data;
   const struct mfrp_pass_desc *d = begin->desc;
   struct mfrp_pass *ps = begin->pass;
   ps->pool = pool;
   memcpy(ps->rts, begin->targets, sizeof(ps->rts));
   ps->nrt = nrt;
   if (ps->zs_on) {
      ps->zs_clear_depth = d->depth.pixel_format ? (float)d->depth.clear[0] : 1.0f;
      ps->zs_clear_stencil = d->stencil.pixel_format ? (uint8_t)d->stencil.clear[1] : 0;
   }
}

static bool
rp_begin_retire(void *data)
{
   if (!in_flight_count)
      return false;
   rp_retire_locked();
   return true;
}
static bool
rp_begin_job(void *data, bool all_load, const struct mf_rt_target *targets)
{
   const struct rp_begin *begin = data;
   return rp_job_begin_targets(begin->pass, all_load, targets);
}
#endif

struct mfrp_pass *
mfrp_pass_begin(const struct mfrp_pass_desc *d, char *err, size_t err_size)
{
   err[0] = 0;
#if 0 /* Rust owns the new pass through commit, including failure cleanup. */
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
#endif
   struct rp_begin begin = {.desc = d};
   static const struct pectin_begin_ops ops = {
      .allocate = rp_begin_allocate, .pending = &rp_pending_ops, .snapshot = rp_begin_snapshot,
      .targets = rp_job_targets, .unlock = compiler_unlock, .log = logf_,
   };
   return pectin_begin_pass(g_ok, d, &begin, &ops, err, err_size);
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

#if 0 /* Retain the previous stage binding callbacks for upstream comparison. */
struct rp_binding_target {
   struct mfrp_pass *pass;
   const struct mfrp_stage_bindings *bindings;
   struct mf_bo **ubos;
   uint32_t *offs;
};

static bool
rp_bind_ubo(void *context, struct pectin_ubo op)
{
   const struct rp_binding_target *target = context;
   struct mfrp_pass *ps = target->pass;
   struct mf_bo **bo = &target->ubos[op.index];
   uint32_t *off = &target->offs[op.index];
   switch (op.source) {
   case RP_UBO_UPLOAD: {
      const struct mfcs_buffer *b = &target->bindings->buffers[op.slot];
      void *dst = rp_alloc(ps, b->bytes_len, bo, off);
      if (!dst)
         return false;
      memcpy(dst, b->bytes, b->bytes_len);
      return true;
   }
   case RP_UBO_BUFFER: {
      const struct mfcs_buffer *b = &target->bindings->buffers[op.slot];
      *bo = rp_wrap_buffer(ps, b, op.shared_read);
      *off = b->offset;
      return *bo != NULL;
   }
   case RP_UBO_ALLOCATE_ZERO: {
      void *z = rp_alloc(ps, RP_ZERO_BYTES, &ps->zero_bo, &ps->zero_off);
      if (!z)
         return false;
      memset(z, 0, RP_ZERO_BYTES);
      __attribute__((fallthrough));
   }
   case RP_UBO_ZERO:
      *bo = ps->zero_bo;
      *off = ps->zero_off;
      return true;
   case RP_UBO_TEXTURE: {
      const struct mfcs_texture *t = &target->bindings->textures[op.slot];
      *bo = rp_wrap_ex(ps, t->handle, t->va, tex_byte_span(t), op.no_sync, true, op.shared_read);
      if (*bo && op.binning) (*bo)->binning = true;
      if (*bo && t->surface_id) (*bo)->surface_id = t->surface_id;
      *off = t->offset;
      return *bo != NULL;
   }
   }
   return false;
}

/* Buffers and textures of one stage into the draw's UBO table. */
static bool
rp_bind_stage(struct mfrp_pass *ps, const struct mfrp_pipeline *p, const struct mfrp_stage_bindings *b,
              bool vertex, struct mf_bo **ubos, uint32_t *offs, char *err, size_t err_size)
{
   _Static_assert(MFCS_PARAM_UBO == 31 && RP_UBO_VS_TEX == 32 && RP_UBO_FS_TEX == 80 && RP_NUM_UBOS == 96,
                  "Rust stage UBO layout");
   const struct rp_stage *st = vertex ? &p->vs : &p->fs;
   struct rp_binding_target target = {ps, b, ubos, offs};
   const uint8_t status = pectin_bind_stage(st->info.buffer_mask, st->tex_mask, vertex, st->read_only,
                                            ps->zero_bo != NULL, b->buffers, b->textures, &target, rp_bind_ubo);
   if (status == RP_UBO_READY)
      return true;
   if (status == RP_UBO_UPLOAD_FAILED)
      snprintf(err, err_size, "%s: out of upload memory", p->name);
   else
      snprintf(err, err_size, "out of memory");
   return false;
}
#endif

#if 0 /* Retain the previous acquisition callback and caller for upstream comparison. */
struct shadow_request {
   struct mfrp_pass *pass;
   const struct mfcs_texture *texture;
   const struct pectin_shadow_key *key;
   const struct pectin_shadow_acquisition *plan;
   struct shadow_cache_ent *entry;
   struct mf_miptree mt;
   struct mf_bo *src;
   struct mf_surface dst;
   uint32_t need;
   char *err;
   size_t err_size;
};

static bool
shadow_acquire_step(void *data, uint8_t step)
{
   struct shadow_request *job = data;
   const struct mfcs_texture *bt = job->texture;
   const struct pectin_shadow_key *key = job->key;
   const enum mf_format mf = key->format;
   switch (step) {
   case SHADOW_MISS:
      mf_perf_record_shadow_miss();
      break;
   case SHADOW_LAYOUT_CHAIN:
      return mf_miptree_layout(&job->mt, bt->width, bt->height, mf, key->levels);
   case SHADOW_LAYOUT_ERROR:
      snprintf(job->err, job->err_size, "%ux%u texture with %u mip levels", bt->width, bt->height, key->levels);
      break;
   case SHADOW_WRAP:
      job->src = rp_wrap_ex(job->pass, bt->handle, bt->va, tex_byte_span(bt), bt->gpu_clean != 0, true, bt->owned_bo);
      if (job->src && bt->surface_id) job->src->surface_id = bt->surface_id;
      return job->src != NULL;
   case SHADOW_BIND_ERROR:
      snprintf(job->err, job->err_size, "could not bind raster mip chain");
      break;
   case SHADOW_PREPARE:
      job->need = job->plan->layout == PECTIN_SHADOW_CHAIN ? job->mt.size
                                                          : mf_surface_uif_size_fmt(bt->width, bt->height, mf);
      return shadow_cache_prepare_locked(key, job->need);
   case SHADOW_ALLOCATE: {
      struct mf_bo *bo = rp_bo_take_locked(job->need, false, "mfrp_tex");
      if (!bo)
         return false;
      if (job->plan->layout == PECTIN_SHADOW_CHAIN)
         mf_surface_init_miptree_level(&job->dst, bo, 0, &job->mt, 0, mf);
      else
         mf_surface_init_uif(&job->dst, bo, 0, bt->width, bt->height, mf);
      break;
   }
   case SHADOW_MEMORY_ERROR:
      snprintf(job->err, job->err_size, "out of GPU memory for a %ux%u texture copy", bt->width, bt->height);
      break;
   case SHADOW_FILL: {
      const struct pectin_shadow_key *raster = job->entry ? &job->entry->key : key;
      const struct mf_miptree *tree = job->entry ? &job->entry->mt : &job->mt;
      struct mf_bo src_bo;
      struct mf_surface source;
      wrap_bo_ex(&src_bo, bt->handle, bt->va, tex_byte_span(bt), bt->gpu_clean != 0, true);
      mf_surface_init_raster(&source, &src_bo, bt->offset, bt->width, bt->height, bt->pitch, mf);
      return tfu_fill_shadow_locked(&source, &job->dst, key->levels, job->plan->copy_now, raster->level_offset,
                                    raster->level_pitch, tree, bt->width, bt->height, bt->pixel_format,
                                    NULL, job->err, job->err_size);
   }
   case SHADOW_INVALIDATE:
      pectin_shadow_finish(job->entry, false, 0);
      break;
   case SHADOW_RECYCLE:
      rp_bo_give_locked(job->dst.bo);
      break;
   case SHADOW_PIN:
      pectin_shadow_pin(job->entry, &g_shadow_lru, job->plan);
      job->dst.levels = key->levels;
      break;
   case SHADOW_HIT:
      mf_perf_record_shadow_hit();
      break;
   case SHADOW_INSERT:
      job->entry = shadow_cache_insert_locked(key, bt->surface_id, &job->dst, &job->mt, job->plan);
      break;
   default: abort();
   }
   return true;
}

/* A render pass owns deferred sources and copies. Compute returns a reference
 * to a completed copy. All allocations and cache pins stay under g_lock. */
static const struct mf_surface *
shadow_acquire_locked(struct mfrp_pass *ps, const struct mfcs_texture *bt, enum mf_format mf,
                      struct cs_shadow_ref *compute, char *err, size_t err_size)
{
   const struct pectin_shadow_key key = pectin_shadow_key(bt, mf);
   uint32_t slot = UINT32_MAX;
   const struct pectin_shadow_acquisition plan = pectin_shadow_select(g_shadow_cache, g_shadow_cache_n, &key,
                                                                     ps != NULL, &slot);
   struct shadow_cache_ent *selected = slot < g_shadow_cache_n ? g_shadow_cache[slot] : NULL;
   struct shadow_request job = {
      .pass = ps, .texture = bt, .key = &key, .plan = &plan, .entry = selected, .err = err, .err_size = err_size,
   };
   if (selected)
      job.dst = selected->dst;
   if (!pectin_shadow_execute(&plan, &job, shadow_acquire_step))
      return NULL;

   if (compute) {
      compute->cache_ent = job.entry;
      if (!job.entry)
         compute->uncached_bo = job.dst.bo;
      compute->dst = job.dst;
      return &compute->dst;
   }

   struct rp_shadow *sh = &ps->shadow[ps->nshadow++];
   memset(sh, 0, sizeof(*sh));
   sh->handle = bt->handle;
   sh->offset = bt->offset;
   sh->pitch = bt->pitch;
   sh->width = bt->width;
   sh->height = bt->height;
   sh->mtl = bt->pixel_format;
   sh->levels = key.levels;
   sh->dst = job.dst;
   sh->cache_ent = job.entry;
   sh->needs_copy = plan.deferred;
   if (plan.deferred) {
      const struct pectin_shadow_key *raster = selected ? &selected->key : &key;
      mf_surface_init_raster(&sh->src, job.src, bt->offset, bt->width, bt->height, bt->pitch, mf);
      sh->mt = selected ? selected->mt : job.mt;
      memcpy(sh->level_offset, raster->level_offset, sizeof(sh->level_offset));
      memcpy(sh->level_pitch, raster->level_pitch, sizeof(sh->level_pitch));
   }
   return &sh->dst;
}
#endif

static struct pectin_wrappers
shadow_wrappers(void *data)
{
   const struct shadow_request *job = data;
   return rp_wrappers(job->pass);
}

#if 0 /* Rust checks out the BO and records its actual size. */
static struct mf_bo *
shadow_allocate(void *data, uint32_t need, uint32_t best, const struct mf_miptree *tree,
                struct pectin_shadow_allocation *allocation)
{
   struct shadow_request *job = data;
   struct mf_bo *bo = rp_bo_acquire_locked(need, false, "mfrp_tex", best);
   if (!bo)
      return NULL;
   if (tree)
      job->mt = *tree;
   *allocation = (struct pectin_shadow_allocation){g_shadow_cache_bytes, g_shadow_cache_n, bo->size};
   return bo;
}

static void
shadow_store_tree(void *data, const struct mf_miptree *tree)
{
   struct shadow_request *job = data;
   job->mt = *tree;
}

static struct pectin_shadow_copy
shadow_copy_inputs(void *data, const struct shadow_cache_ent *entry, const struct mf_surface *fresh)
{
   const struct shadow_request *job = data;
   const struct mfcs_texture *bt = job->texture;
   const struct pectin_shadow_key *raster = entry ? &entry->key : job->key;
   return (struct pectin_shadow_copy){
      .destination = entry ? &entry->dst : fresh, .tree = entry ? &entry->mt : &job->mt,
      .offsets = raster->level_offset, .pitches = raster->level_pitch, .error = job->err, .capacity = job->err_size,
      .width = bt->width, .height = bt->height, .format = bt->pixel_format, .levels = job->key->levels,
   };
}

static struct shadow_cache_ent *
shadow_create_entry(void *data, const struct mf_surface *destination)
{
   const struct shadow_request *job = data;
   struct shadow_cache_ent *entry = calloc(1, sizeof(*entry));
   if (entry) {
      entry->key = *job->key;
      entry->surface_id = job->texture->surface_id;
      entry->mt = job->mt;
      entry->dst = *destination;
   }
   return entry;
}

/* The compiler lock spans selection, pin publication and binding.
 * The borrowed descriptor and key survive only through shadow_finish. */
static void
shadow_begin(void *data, const struct mfcs_texture *bt, const struct pectin_shadow_selection *selection, uint32_t slot)
{
   struct shadow_request *job = data;
   if (job->compute)
      memset(&job->compute[slot], 0, sizeof(job->compute[slot]));
#if 0 /* Rust records the acquisition before allocation or after pinning. */
   if (!selection->entry)
      mf_perf_record_shadow_miss();
#endif
   job->texture = bt;
   job->key = &selection->key;
   job->mt = (struct mf_miptree){0};
}

static const struct mf_surface *
shadow_finish(void *data, const struct pectin_shadow_selection *selection, struct pectin_shadow_result result,
              uint32_t slot, const struct mf_surface *fresh, const struct mf_surface *source)
{
   struct shadow_request *job = data;
   const struct mfcs_texture *bt = job->texture;
   job->texture = NULL;
   job->key = NULL;
   struct mfrp_pass *ps = job->pass;
   char *err = job->err;
   size_t err_size = job->err_size;
   struct shadow_cache_ent *entry = result.entry;
   struct mf_surface dst;
   switch (result.status) {
   case SHADOW_READY:
      dst = *fresh;
      break;
   case SHADOW_REUSED:
      dst = entry->dst;
      dst.levels = selection->key.levels;
#if 0 /* Rust records the acquisition before allocation or after pinning. */
      if (selection->plan.hit)
         mf_perf_record_shadow_hit();
      else
         mf_perf_record_shadow_miss();
#endif
      break;
   case SHADOW_LAYOUT_ERROR:
      snprintf(err, err_size, "%ux%u texture with %u mip levels", bt->width, bt->height, selection->key.levels);
      return NULL;
   case SHADOW_BIND_ERROR:
      snprintf(err, err_size, "could not bind raster mip chain");
      return NULL;
   case SHADOW_MEMORY_ERROR:
      snprintf(err, err_size, "out of GPU memory for a %ux%u texture copy", bt->width, bt->height);
      return NULL;
   case SHADOW_FILL_ERROR:
      return NULL; /* TFU already supplied the diagnostic. */
   default: abort();
   }

   if (job->compute) {
      struct cs_shadow_ref *compute = &job->compute[slot];
      compute->cache_ent = entry;
      if (!entry)
         compute->uncached_bo = dst.bo;
      compute->dst = dst;
      return &compute->dst;
   }

   struct rp_shadow *sh = &ps->shadow[ps->nshadow++];
   memset(sh, 0, sizeof(*sh));
   sh->handle = bt->handle;
   sh->offset = bt->offset;
   sh->pitch = bt->pitch;
   sh->width = bt->width;
   sh->height = bt->height;
   sh->mtl = bt->pixel_format;
   sh->levels = selection->key.levels;
   sh->dst = dst;
   sh->cache_ent = entry;
   sh->needs_copy = selection->plan.deferred;
   if (selection->plan.deferred) {
      const struct pectin_shadow_key *raster = entry ? &entry->key : &selection->key;
      sh->src = *source;
      sh->mt = entry ? entry->mt : job->mt;
      memcpy(sh->level_offset, raster->level_offset, sizeof(sh->level_offset));
      memcpy(sh->level_pitch, raster->level_pitch, sizeof(sh->level_pitch));
   }
   return &sh->dst;
}

static uint32_t
shadow_views(void *data, struct pectin_job_view copies[32])
{
   const struct shadow_request *job = data;
   rp_job_views(job->pass, copies, true);
   return job->pass->nshadow;
}

static const struct mf_surface *
shadow_existing(void *data, uint32_t slot)
{
   const struct shadow_request *job = data;
   if (slot != UINT32_MAX)
      return &job->pass->shadow[slot].dst;
   snprintf(job->err, job->err_size, "more than %u sampled textures in one render pass", RP_MAX_SHADOWS);
   return NULL;
}

#endif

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
   .wrappers = shadow_wrappers, .cache = &rp_cache_ops, .queue = &rp_queue,
   .calloc = calloc, .clock = &g_shadow_lru, .output = shadow_output,
};

#ifdef PECTIN_COMPILER_COMPARISON
static int
shadow_acquire_and_copy_locked(const struct mfcs_texture *bt, enum mf_format mf,
                               struct cs_shadow_ref *out, char *err, size_t err_size)
{
   struct shadow_request request = {.compute = out, .err = err, .err_size = err_size};
   return pectin_test_shadow(&request, &shadow_ops, bt, mf, false) != NULL;
}

static const struct mf_surface *
rp_shadow(struct mfrp_pass *ps, const struct mfcs_texture *bt, enum mf_format mf, char *err, size_t err_size)
{
   struct shadow_request request = {.pass = ps, .err = err, .err_size = err_size};
   return pectin_test_shadow(&request, &shadow_ops, bt, mf, true);
}
#endif

static uint32_t g_last_vb_stride;
uint32_t
mfrp_debug_last_vb_stride(void)
{
   return g_last_vb_stride;
}

#if 0 /* Retain the previous vertex binding callbacks for upstream comparison. */
struct rp_vertex_target {
   struct mfrp_pass *pass;
   const struct mfcs_buffer *buffers;
   struct mf_draw *draw;
};

static bool
rp_bind_vertex_buffer(void *context, uint8_t buffer, uint8_t slot, uint32_t stride, bool upload)
{
   const struct rp_vertex_target *target = context;
   const struct mfcs_buffer *b = &target->buffers[buffer];
   struct mf_vertex_buffer *vb = slot == 0 ? &target->draw->vb : &target->draw->extra_vbs[slot - 1];
   if (upload) {
      void *dst = rp_alloc(target->pass, b->bytes_len, &vb->bo, &vb->offset);
      if (!dst)
         return false;
      memcpy(dst, b->bytes, b->bytes_len);
   } else {
      /* As in rp_draw, a null wrapper is left for draw encoding. */
      vb->bo = rp_wrap_buffer(target->pass, b, true);
      vb->offset = b->offset;
   }
   vb->stride = stride;
   if (slot == 0)
      g_last_vb_stride = stride;
   return true;
}

static bool
rp_bind_vertices(struct mfrp_pass *ps, const struct mfrp_pipeline *p, const struct mfcs_buffer *buffers,
                 struct mf_draw *d, char *err, size_t err_size)
{
   _Static_assert(ARRAY_SIZE(d->extra_vbs) == 4 && ARRAY_SIZE(d->attr_vb) == MFRP_MAX_ATTRS &&
                  ARRAY_SIZE(d->attr_divisor) == MFRP_MAX_ATTRS && ARRAY_SIZE(d->attr_offsets) == MFRP_MAX_ATTRS &&
                  ARRAY_SIZE(d->attr_type) == MFRP_MAX_ATTRS, "Rust vertex slots");
   struct rp_vertex_target target = {ps, buffers, d};
   const struct pectin_vertex_slots result = pectin_bind_vertices(p->nattrs, p->attr_buf, p->layout, buffers,
                                                                   &target, rp_bind_vertex_buffer);
   memcpy(d->attr_vb, result.slots, result.count * sizeof(*d->attr_vb));
   memcpy(d->attr_divisor, result.divisors, result.count * sizeof(*d->attr_divisor));
   memcpy(d->attr_offsets, p->attr_off, result.count * sizeof(*d->attr_offsets));
   memcpy(d->attr_type, p->attr_type, result.count * sizeof(*d->attr_type));
   if (result.status == RP_VERTEX_READY)
      return true;
   if (result.status == RP_VERTEX_FULL)
      snprintf(err, err_size, "%s: attributes from more than 5 vertex buffers", p->name);
   else if (result.status == RP_VERTEX_UNBOUND)
      snprintf(err, err_size, "%s: vertex buffer %u is not bound", p->name, result.buffer);
   else
      snprintf(err, err_size, "%s: out of upload memory", p->name);
   return false;
}
#endif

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

#ifdef PECTIN_COMPILER_COMPARISON
/* test_mip_cache.c includes this helper to set up mixed coverage.
 * The hardware clip window intersects this scissor with the viewport.
 * A draw whose vertex transform we don't know can cover at most this area. */
static void
rp_record_clip(const struct mfrp_pass *ps, struct rp_qc_bounds *q, const struct mf_draw *d)
{
   if (d->has_scissor && pectin_partial_clip(ps->width, ps->height, d->sc_x0, d->sc_y0, d->sc_x1, d->sc_y1))
      q->clip = (struct mf_rect){d->sc_x0, d->sc_y0, d->sc_x1, d->sc_y1};
}
#endif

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

#if 0 /* Rust owns counter allocation, initialization and result selection. */
/* The counter for the result at an offset, or NULL with a reason. */
static struct mf_bo *
rp_counter_storage_locked(struct mfrp_pass *ps, uint32_t offset, struct pectin_counter counter, uint32_t *at,
                          char *err, size_t err_size)
{
   if (!ps->vis_results || counter.buffer == UINT32_MAX) {
      snprintf(err, err_size, "visibility result at offset %u: no 8 bytes for it in the pass's result buffer", offset);
      return NULL;
   }
   if (!ps->vis_mode)
      ps->vis_mode = calloc(RP_MAX_COUNTERS, 1);
   struct mf_bo **bo = &ps->vis_bo[counter.buffer];
   if (ps->vis_mode && !*bo) {
      const uint32_t size = RP_COUNTER_BYTES;
      *bo = mf_bo_create(&g_dev, size, "mfrp_counters");
      if (*bo && (*bo)->map)
         memset((*bo)->map, 0, size);
   }
   if (!ps->vis_mode || !*bo || !(*bo)->map) {
      snprintf(err, err_size, "out of GPU memory for visibility results");
      return NULL;
   }
   *at = counter.offset;
   return *bo;
}

#endif

int
mfrp_pass_count_at(struct mfrp_pass *ps, uint32_t offset, int boolean, char *err, size_t err_size)
{
   pthread_mutex_lock(&g_lock);
#if 0 /* Rust selects the result slot and mode together with the hardware counter. */
   uint32_t at;
   const struct pectin_counter counter = pectin_pass_counter(offset, ps->vis_size);
   const bool ok = rp_counter_storage_locked(ps, offset, counter, &at, err, err_size) != NULL;
   if (ok)
      ps->vis_mode[offset / 8] = boolean ? 1 : 2;
#elif 0
   const struct pectin_visibility_target target = pectin_visibility_target(offset, ps->vis_size, boolean);
   const bool ok = rp_counter_storage_locked(ps, offset, target.counter, &at, err, err_size) != NULL;
   if (ok)
      ps->vis_mode[target.index] = target.mode;
#else
   const struct pectin_counter_storage storage = rp_counters(ps, err, err_size);
   const bool ok = pectin_select_counter(&storage, offset, ps->vis_size, boolean);
#endif
   pthread_mutex_unlock(&g_lock);
   return ok;
}

#if 0 /* Rust consumes mapped counter blocks in order after submission. */
/* The last job has run: hand its counts over. */
static bool
rp_write_visibility_locked(struct mfrp_pass *ps)
{
   for (uint32_t b = 0; b < ARRAY_SIZE(ps->vis_bo); b++) {
      if (!ps->vis_bo[b])
         continue;
      if (g_dev.ops->bo_sync && !g_dev.ops->bo_sync(g_dev.backend, ps->vis_bo[b]))
         return false;
      /* A failed allocation without a mapping never activates a slot. */
      if (!ps->vis_bo[b]->map)
         continue;
      const uint32_t first = b * RP_BO_COUNTERS;
      pectin_pass_visibility(ps->vis_mode + first, ps->vis_bo[b]->map, ps->vis_results + first * 8, ps->vis_add);
   }
   return true;
}
#endif

#if 0 /* Rust synchronizes mapped visibility BOs through the active V3D backend. */
static struct pectin_visibility
rp_visibility(void *data, uint32_t b)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   _Static_assert(RP_MAX_COUNTERS == 32768 && RP_BO_COUNTERS == 1024 && RP_COUNTER_BYTES == 65536,
                  "Rust visibility block layout");
   if (!ps->vis_bo[b])
      return (struct pectin_visibility){.ok = true};
   if (g_dev.ops->bo_sync && !g_dev.ops->bo_sync(g_dev.backend, ps->vis_bo[b]))
      return (struct pectin_visibility){0};
   if (!ps->vis_bo[b]->map)
      return (struct pectin_visibility){.ok = true};
   const uint32_t first = b * RP_BO_COUNTERS;
   return (struct pectin_visibility){
      .modes = ps->vis_mode + first, .gpu = ps->vis_bo[b]->map, .results = ps->vis_results + first * 8,
      .add = ps->vis_add, .ok = true,
   };
}
#else
static struct pectin_visibility
rp_visibility(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   _Static_assert(RP_MAX_COUNTERS == 32768 && RP_BO_COUNTERS == 1024 && RP_COUNTER_BYTES == 65536,
                  "Rust visibility block layout");
   return (struct pectin_visibility){ps->vis_mode, ps->vis_bo, ps->vis_results, ps->vis_add};
}
#endif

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

#if 0 /* Rust updates the private stencil state before each subdraw. */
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
#endif

static struct pectin_draw_batch
rp_draw_batch(const void *data)
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pipeline *p = ctx->st->pipeline;
   const struct mfrp_pass *ps = ctx->ps;
   const bool attached = ps->nrt && ps->rts[0].surf.bo;
   return (struct pectin_draw_batch){
      .samples = p->samples, .pass_samples = ps->samples, .targets = p->nrt, .layers = ps->layers,
      .first_attached = attached, .pass_format = attached ? ps->rts[0].surf.format : 0,
      .pipeline_format = p->rt_fmt[0],
      .reads_addresses = {p->vs.info.reads_addresses, p->fs.info.reads_addresses},
      .vertex_read_only = p->vs.read_only, .fragment_read_only = p->fs.read_only,
      .fixed_position = p->qc_fixed_position, .stencil = p->fs.info.writes_stencil,
   };
}

#if 0 /* Rust prepares the key and selects the variant before taking g_lock. */
static bool
rp_draw_prepare(struct rp_draw_context *ctx)
{
   const struct mfrp_draw_state *st = ctx->st;
   const struct mfrp_draw *dr = ctx->dr;
   struct mfrp_pipeline *p = st->pipeline;
   char *err = ctx->err;
   size_t err_size = ctx->err_size;
   if (!rp_ensure_translated(p, err, err_size))
      return false;
   const struct pectin_primitive prim = pectin_render_primitive(rp_shader_io(p), dr->primitive, p->vertex_only,
                                                                 st->fill_mode, st->flip_point_coord, st->restart);
   if (prim.kind == UINT8_MAX) {
      snprintf(err, err_size, "primitive type %u is not supported", dr->primitive);
      return false;
   }
   ctx->prim = prim;
   return rp_build_key(p, st, &st->vs, &st->fs, prim, &ctx->key, ctx->samplers, err, err_size);
}
#endif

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

#if 0 /* Retain the previous parameter upload for upstream comparison. */
static bool
rp_draw_params(struct rp_draw_context *ctx)
{
   struct mfrp_pass *ps = ctx->ps;
   const struct mfrp_draw_state *st = ctx->st;
   const struct mfrp_draw *dr = ctx->dr;
   struct mfrp_pipeline *p = st->pipeline;
   struct rp_variant *v = ctx->v;
   if (mf_perf_tracing()) {
      if (ps->width >= 1280 && ps->height >= 720) {
         const unsigned b = p->nattrs ? p->attr_buf[0] : 0;
         mf_perf_trace("V%u/i%u/p%u/f%u/a%u,%u,%u,%u/%s/q%u", dr->vertex_count, dr->indexed, dr->primitive,
                       (unsigned)p->qc_fixed_position, b, p->attr_off[0], p->layout[b].stride, p->attr_comps[0],
                       p->name, v->rp.fs.qpu_count);
      }
      else
         mf_perf_trace("N%s/i%u", p->name, v->rp.fs.qpu_count);
      uint8_t modes[MFCS_MAX_TEXTURES];
      pectin_render_trace_bindings(p->fs.tex_mask, ctx->key.raster_fragment_mask, st->fs.textures, modes);
      for (unsigned t = 0; t < MFCS_MAX_TEXTURES; ++t) {
         if (!modes[t])
            continue;
         const struct mfcs_texture *bt = &st->fs.textures[t];
         mf_perf_trace("B%u.%u/g%llu/f%u/%ux%u/s%u/%c/h%u/%s", bt->handle, bt->offset,
                       (unsigned long long)bt->gen, bt->pixel_format, bt->width, bt->height, t, modes[t],
                       ps->rts[0].surf.bo ? ps->rts[0].surf.bo->handle : 0u, p->name);
      }
   }

   ctx->used = NULL;
   struct mf_bo *tb;
   uint32_t toff;
   /* The job keeps these tables until encoding. Upload the mip table
    * through the last slot the variant reads. */
   ctx->ubos = calloc(RP_NUM_UBOS, sizeof(*ctx->ubos));
   ctx->offs = calloc(RP_NUM_UBOS, sizeof(*ctx->offs));
   _Static_assert(RP_PARAM_BYTES == 528 && RP_MIP_TABLE == 768 && RP_MIP_SLOT_BYTES == 256,
                  "Rust render parameter layout");
   const uint32_t pbytes = pectin_render_param_bytes(v->mip_used);
   uint8_t *pb = rp_alloc(ps, pbytes, &tb, &toff);
   if (!ctx->ubos || !ctx->offs || !pb) {
      snprintf(ctx->err, ctx->err_size, "%s: out of memory", p->name);
      return false;
   }
   memset(pb, 0, pbytes);
   pectin_render_params((uint32_t *)pb, dr->base_vertex, v->mip_used, st->vs.textures, st->fs.textures);
   ctx->ubos[MFCS_PARAM_UBO] = tb;
   ctx->offs[MFCS_PARAM_UBO] = toff;
   memset(&ctx->draw, 0, sizeof(ctx->draw));
   ctx->draw.pipeline = &v->rp;
   ctx->draw.ubos = ctx->ubos;
   ctx->draw.ubo_offsets = ctx->offs;
   ctx->draw.ubo_count = RP_NUM_UBOS;
   return true;
}
#endif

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

#if 0 /* Rust writes vertex and texture events from the selected draw. */
static void
rp_draw_trace_vertex(void *data, bool detailed)
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pipeline *p = ctx->st->pipeline;
   const struct mfrp_draw *dr = ctx->dr;
   const unsigned count = ctx->v->rp.fs.qpu_count;
   if (detailed) {
      const unsigned b = p->nattrs ? p->attr_buf[0] : 0;
      mf_perf_trace("V%u/i%u/p%u/f%u/a%u,%u,%u,%u/%s/q%u", dr->vertex_count, dr->indexed, dr->primitive,
                    (unsigned)p->qc_fixed_position, b, p->attr_off[0], p->layout[b].stride, p->attr_comps[0],
                    p->name, count);
   } else {
      mf_perf_trace("N%s/i%u", p->name, count);
   }
}

static void
rp_draw_trace_bindings(void *data, const uint8_t modes[MFCS_MAX_TEXTURES])
{
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pass *ps = ctx->ps;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; ++t) {
      if (!modes[t])
         continue;
      const struct mfcs_texture *bt = &ctx->st->fs.textures[t];
      mf_perf_trace("B%u.%u/g%llu/f%u/%ux%u/s%u/%c/h%u/%s", bt->handle, bt->offset,
                    (unsigned long long)bt->gen, bt->pixel_format, bt->width, bt->height, t, modes[t],
                    ps->rts[0].surf.bo ? ps->rts[0].surf.bo->handle : 0u, ctx->st->pipeline->name);
   }
}

#endif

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
#if 0 /* Rust selects, retains and clears the next mapped upload. */
   const struct rp_draw_context *ctx = data;
   const struct mfrp_pass *ps = ctx->ps;
   _Static_assert(ARRAY_SIZE(ps->arena) == 64, "Rust upload arena limit");
   const uint32_t capacity = ps->narena ? ps->arena[ps->narena - 1]->size : 0;
   return (struct pectin_upload_arena){ps->narena, ps->arena_used, capacity};
}

static void *
rp_draw_map(void *data, struct pectin_upload plan, uint32_t best)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   if (plan.allocate) {
      struct mf_bo *b = rp_bo_acquire_locked(plan.allocate, true, "mfrp_upload", best);
      if (!b || !b->map)
         return NULL;
      ps->arena[ps->narena++] = b;
   }
   ctx->upload = ps->arena[ps->narena - 1];
   ctx->upload_offset = plan.offset;
   ps->arena_used = plan.end;
   mf_bo_wrote(ctx->upload, ps->arena_used);
   void *p = (uint8_t *)ctx->upload->map + plan.offset;
   memset(p, 0, plan.end - plan.offset);
   return p;
}

#else
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   _Static_assert(ARRAY_SIZE(ps->arena) == 64, "Rust upload arena limit");
   return (struct pectin_upload_arena){&ps->arena, &ps->narena, &ps->arena_used, &ctx->upload, &ctx->upload_offset};
}
#endif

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

#if 0 /* The Rust binder publishes its UBOs directly. */
static bool
rp_draw_ubo(void *data, bool vertex, struct pectin_ubo op, void *dst, struct mf_bo *wrapped)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   const struct mfrp_stage_bindings *stage = vertex ? &ctx->st->vs : &ctx->st->fs;
   struct mf_bo **bo = &ctx->ubos[op.index];
   uint32_t *off = &ctx->offs[op.index];
   switch (op.source) {
   case RP_UBO_UPLOAD: {
      const struct mfcs_buffer *b = &stage->buffers[op.slot];
      *bo = ctx->upload;
      *off = ctx->upload_offset;
      memcpy(dst, b->bytes, b->bytes_len);
      return true;
   }
   case RP_UBO_BUFFER: {
      const struct mfcs_buffer *b = &stage->buffers[op.slot];
      *bo = wrapped;
      *off = b->offset;
      return *bo != NULL;
   }
   case RP_UBO_ALLOCATE_ZERO:
      ps->zero_bo = ctx->upload;
      ps->zero_off = ctx->upload_offset;
      memset(dst, 0, RP_ZERO_BYTES);
      __attribute__((fallthrough));
   case RP_UBO_ZERO:
      *bo = ps->zero_bo;
      *off = ps->zero_off;
      return true;
   case RP_UBO_TEXTURE: {
      const struct mfcs_texture *t = &stage->textures[op.slot];
      *bo = wrapped;
      *off = t->offset;
      return *bo != NULL;
   }
   }
   return false;
}
#endif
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

#if 0 /* Rust writes all five vertex slots directly. */
static void
rp_draw_vertex(void *data, uint8_t buffer, uint8_t slot, uint32_t stride, void *dst, struct mf_bo *wrapped)
{
   struct rp_draw_context *ctx = data;
   const struct mfcs_buffer *b = &ctx->st->vs.buffers[buffer];
   struct mf_vertex_buffer *vb = slot == 0 ? &ctx->draw.vb : &ctx->draw.extra_vbs[slot - 1];
   if (dst) {
      vb->bo = ctx->upload;
      vb->offset = ctx->upload_offset;
      memcpy(dst, b->bytes, b->bytes_len);
   } else {
      /* A null wrapper is left for draw encoding. */
      vb->bo = wrapped;
      vb->offset = b->offset;
   }
   vb->stride = stride;
   if (slot == 0)
      g_last_vb_stride = stride;
}
#endif

static void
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
#if 0 /* Rust reports failure after the completed prefix is installed. */
   if (result->status == RP_VERTEX_READY)
      return true;
   if (result->status == RP_VERTEX_FULL)
      snprintf(ctx->err, ctx->err_size, "%s: attributes from more than 5 vertex buffers", p->name);
   else if (result->status == RP_VERTEX_UNBOUND)
      snprintf(ctx->err, ctx->err_size, "%s: vertex buffer %u is not bound", p->name, result->buffer);
   else
      snprintf(ctx->err, ctx->err_size, "%s: out of upload memory", p->name);
   return false;
#endif
}

#if 0 /* Retain the previous used-buffer loop for upstream comparison. */
static bool
rp_draw_used(struct rp_draw_context *ctx, bool read_only)
{
   const struct mfrp_draw_state *st = ctx->st;
   if (!st->used_count)
      return true;
   ctx->used = calloc(st->used_count, sizeof(*ctx->used));
   for (uint32_t i = 0; ctx->used && i < st->used_count; i++)
      if (!(ctx->used[i] = rp_wrap_buffer(ctx->ps, &st->used[i], read_only)))
         break;
   if (!ctx->used || !ctx->used[st->used_count - 1]) {
      snprintf(ctx->err, ctx->err_size, "out of memory");
      return false;
   }
   ctx->draw.used = ctx->used;
   ctx->draw.used_count = st->used_count;
   return true;
}
#endif

static struct mf_bo **
rp_draw_used_storage(void *data, uint32_t count)
{
   struct rp_draw_context *ctx = data;
   ctx->used = calloc(count, sizeof(*ctx->used));
   return ctx->used;
}

#if 0 /* Retain the previous draw path for upstream comparison. */
static uint32_t
rp_draw_targets(struct rp_draw_context *ctx)
{
   const struct mfrp_draw_state *st = ctx->st;
   struct mfrp_pipeline *p = st->pipeline;
   if (g_log) {
      char tl[256];
      pectin_render_texture_log(p->fs.tex_mask, st->fs.textures, tl);
      logf_("mfrp:  draw %s v%u (%u vertices, %u instances) fs textures%s", p->name, ctx->v->serial,
            ctx->dr->vertex_count, ctx->dr->instance_count, tl);
   }
   memset(ctx->rts, 0, sizeof(ctx->rts));
   for (unsigned i = 0; i < p->nrt; i++)
      ctx->rts[i] = pectin_render_target(p->color[i], p->rt_fmt[i], p->ms.software_blend);
   ctx->draw.rt = ctx->rts;
   return ctx->ps->job.nrt;
}
#endif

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

#if 0 /* Rust attaches the selected counter directly to the draw. */
static bool
rp_draw_counter(void *data, uint32_t offset, struct pectin_counter counter)
{
   struct rp_draw_context *ctx = data;
   struct mf_draw *d = &ctx->draw;
   d->counter_bo = rp_counter_storage_locked(ctx->ps, offset, counter, &d->counter_offset, ctx->err, ctx->err_size);
   return d->counter_bo != NULL;
}

#else
static struct pectin_counter_storage
rp_draw_counter(void *data)
{
   struct rp_draw_context *ctx = data;
   struct pectin_counter_storage storage = rp_counters(ctx->ps, ctx->err, ctx->err_size);
   storage.selected = &ctx->draw.counter_bo;
   storage.at = &ctx->draw.counter_offset;
   return storage;
}
#endif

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
#if 0 /* Rust checks the selected index before wrapping it. */
   if (dr->indexed) {
      if (!dr->index.handle) {
         snprintf(ctx->err, ctx->err_size, "%s: index buffer has no GPU memory", p->name);
         return false;
      }
   }
#if 0 /* Rust now binds the index, raster state and attributes after this step. */
   struct mfrp_pass *ps = ctx->ps;
   if (dr->indexed) {
      d->index_bo = rp_wrap_buffer(ps, &dr->index, true);
      d->index_offset = dr->index.offset;
      d->index_buffer_size = dr->index.size;
      d->primitive_restart = ctx->prim.restart;
   }
   rp_set_raster(d, st, dr);
   return rp_bind_vertices(ps, p, st->vs.buffers, d, ctx->err, ctx->err_size);
#endif
#endif
   return true;
}

#if 0 /* Rust inspects the active draw and pass before splitting. */
static struct pectin_draw_budget
rp_draw_budget(void *data, struct pectin_job_view *copies, struct pectin_job_view *units)
{
   const struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
   _Static_assert(MF_MAX_JOB_BOS == 64 && RP_MAX_SHADOWS == 32, "Rust draw capacity");
   _Static_assert(RP_BOUND_DRAWS == 64, "Rust draw bounds capacity");
   struct pectin_draw_budget budget = { .draws = ps->job.draw_count, .units = ctx->v->nunits };
   if (budget.draws) {
#if 0 /* The Rust compiler calls V3D preflight before and after texture binding. */
      budget.buffers = ps->job.bo_count;
      budget.new_buffers = mf_job_draw_new_bos(&ps->job, &ctx->draw);
#endif
      _Static_assert(MF_MAX_DRAW_TEXTURES <= 32, "fragment texture view capacity");
      if (ps->nshadow && budget.units) {
         rp_job_views(ps, copies, false);
         for (uint32_t u = 0; u < budget.units; u++) {
            const struct mfcs_texture *bt = &ctx->st->fs.textures[ctx->v->units[u].tex];
            units[u] = bt->handle ? job_view(bt, 0) : (struct pectin_job_view){0};
         }
      }
      budget.shadows = ps->nshadow;
      budget.transient_depth = ps->has_depth && !ps->zs[0].surf.bo;
      budget.transient_stencil = ps->has_stencil && !ps->zs[1].surf.bo;
   }
   return budget;
}
#endif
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

#if 0 /* Rust traces the selected texture and sampler before acquiring a shadow. */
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
#endif

static void
rp_draw_bind_texture(void *data, uint32_t u, const struct pectin_tmu_binding *binding, const struct mf_surface *surface)
{
   struct rp_draw_context *ctx = data;
   struct mf_texture_binding *tb = &ctx->draw.textures[u];
   tb->surface = surface;
   if (surface)
      rp_sampler_state(tb, binding->state);
}

#if 0 /* Retain the previous draw path for upstream comparison. */
static bool
rp_draw_fixed(struct rp_draw_context *ctx, uint32_t slot)
{
   struct mfrp_pass *ps = ctx->ps;
   const struct mfrp_draw_state *st = ctx->st;
   const struct mfrp_draw *dr = ctx->dr;
   const struct mf_draw *d = &ctx->draw;
   const struct pectin_bound_draw draw = {
      .viewport = {d->vp_x, d->vp_y, d->vp_w, d->vp_h}, .width = ps->width, .height = ps->height,
      .vertices = dr->vertex_count, .stride = d->vb.stride, .instances = dr->instance_count,
      .primitive = dr->primitive, .index_type = dr->indexed ? dr->index_type : 0,
      .offset = dr->vertex_start || dr->base_vertex || dr->base_instance,
   };
   const struct pectin_fixed_layout layout = pectin_fixed_layout(
      draw, dr->indexed, ctx->ubos[2] != NULL, ctx->ubos[2] == ps->zero_bo, st->vs.buffers);
   if (!layout.valid)
      return false;
   ps->qc[slot] = (struct rp_qc_bounds){
      .strip = layout.strip,
      .vertex = d->vb.bo, .matrix = ctx->ubos[2], .index = d->index_bo,
      .voff = d->vb.offset, .moff = ctx->offs[2], .ioff = d->index_offset, .n = dr->vertex_count,
      .index_bytes = layout.index_bytes, .vertex_bytes = layout.vertex_bytes
   };
   return true;
}
#endif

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

#if 0 /* Rust formats the selected draw failure and controls cleanup. */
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
#if 0 /* Reuse the locked preflight count. */
               ps->job.bo_count + mf_job_draw_new_bos(&ps->job, &ctx->draw), MF_MAX_JOB_BOS);
#else
               ctx->referenced_buffers, MF_MAX_JOB_BOS);
#endif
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
#endif
static void
rp_release_draw_tables(void *data)
{
   struct rp_draw_context *ctx = data;
   free(ctx->ubos);
   free(ctx->used);
   free(ctx->offs);
}

#if 0 /* Rust records the failed draw and diagnostic before unlock. */
static void
rp_draw_failed(void *data)
{
   struct rp_draw_context *ctx = data;
   ctx->ps->failed = true;
   logf_("mfrp: draw failed: %s", ctx->err);
}
#endif
static uint32_t
rp_draw_step(void *data, uint8_t step, uint32_t arg)
{
   struct rp_draw_context *ctx = data;
   struct mfrp_pass *ps = ctx->ps;
#if 0 /* The variant and binding cases below now live in Rust. */
   const struct mfrp_draw_state *st = ctx->st;
   struct mfrp_pipeline *p = st->pipeline;
#endif
   struct mf_draw *d = &ctx->draw;
   switch (step) {
#if 0 /* Rust checks the counts before acquiring a variant. */
   case RP_DRAW_NONEMPTY:
      return ctx->dr->vertex_count && ctx->dr->instance_count;
#endif
#if 0 /* Rust acquires the specialized or general variant directly. */
   case RP_DRAW_PREPARE:
      return rp_draw_prepare(ctx);
   case RP_DRAW_VALUES_VARIANT:
      ctx->v = rp_values_variant(p, st, &ctx->key);
      return ctx->v != NULL;
   case RP_DRAW_GENERAL_VARIANT:
      ctx->v = rp_get_variant(p, &ctx->key, ctx->err, ctx->err_size);
      return ctx->v != NULL;
#endif

   case RP_DRAW_LOCK:
      pthread_mutex_lock(&g_lock);
      return true;
#if 0 /* The Rust draw now calls the parameter and binding code directly. */
   case RP_DRAW_PARAMS:
      return rp_draw_params(ctx);
   case RP_DRAW_BIND_VERTEX:
   case RP_DRAW_BIND_FRAGMENT: {
      const bool vertex = step == RP_DRAW_BIND_VERTEX;
      return rp_bind_stage(ps, p, vertex ? &st->vs : &st->fs, vertex, ctx->ubos, ctx->offs, ctx->err, ctx->err_size);
   }
#endif
   case RP_DRAW_BIND_USED:
      d->used = ctx->used;
      d->used_count = arg;
      return true;
#if 0 /* Retain the previous draw path for upstream comparison. */
   case RP_DRAW_TARGETS:
      return rp_draw_targets(ctx);
   case RP_DRAW_VIEWPORT:
      d->has_blend_color = st->has_blend_color;
      memcpy(d->blend_color, st->blend_color, sizeof(d->blend_color));
      if (!rp_set_viewport(d, st))
         return false;
      if (ps->job.has_zs)
         rp_set_depth_stencil(d, st, ps->has_depth, ps->has_stencil);
      return true;
   case RP_DRAW_VISIBILITY:
      return st->visibility;
   case RP_DRAW_COUNTER:
      d->counter_bo = rp_counter_locked(ps, arg, &d->counter_offset, ctx->err, ctx->err_size);
      return d->counter_bo != NULL;
#endif

   case RP_DRAW_VERTICES:
      return rp_draw_vertices(ctx);
#if 0 /* Rust inspects the current job under the lock. */
   case RP_DRAW_HAS_ROOM:
      return mf_job_has_room(&ps->job, 8192, arg);
#endif
#if 0 /* Rust runs draw splits directly against rp_completion_ops. */
   case RP_DRAW_SPLIT_RESOURCES:
   case RP_DRAW_SPLIT_LIST:
      return rp_split(ps, step == RP_DRAW_SPLIT_RESOURCES ? MF_RP_RESOURCE : MF_RP_LIST, ctx->err, ctx->err_size);
#endif

   case RP_DRAW_BUFFERS:
      d->num_textures = ctx->v->nunits;
#if 0 /* Rust preflights and encodes the bound draw directly. */
      return ps->job.bo_count + mf_job_draw_new_bos(&ps->job, d);
   case RP_DRAW_ENCODE:
      return mf_job_draw(&ps->job, d);
#else
      return true;
#endif
#if 0 /* Rust marks the pass after a successful draw. */
   case RP_DRAW_MARK_WRITE:
      ps->writes_memory = true;
      return true;
#endif
#if 0 /* Rust retains the draw index returned by encoding. */
   case RP_DRAW_BOUNDS_SLOT:
      return ps->njobs == 1 ? ps->job.draw_count : 0;
#endif
#if 0 /* Retain the previous draw path for upstream comparison. */
   case RP_DRAW_FIXED:
      return rp_draw_fixed(ctx, arg);
   case RP_DRAW_CLIP:
      rp_record_clip(ps, &ps->qc[arg], d);
      return true;
#endif

   case RP_DRAW_CLIP:
      ps->qc[arg].clip = (struct mf_rect){d->sc_x0, d->sc_y0, d->sc_x1, d->sc_y1};
      return true;
#if 0 /* Rust releases tables and marks a failed pass before unlocking. */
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
#endif
   case RP_DRAW_FINISH:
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
#if 0 /* Rust handles preflight, translation and the stencil state copy. */
   if (!ps || !p) {
      snprintf(err, err_size, "draw without a pass or pipeline");
      return 0;
   }
   if (!rp_ensure_translated(p, err, err_size))
      return 0;
   const bool attached = ps->nrt && ps->rts[0].surf.bo;
   struct pectin_draw_batch batch = {
      .samples = p->samples, .pass_samples = ps->samples, .targets = p->nrt, .layers = ps->layers,
#if 0 /* Rust checks target compatibility and indirect resource usage. */
      .first_attached = ps->nrt && ps->rts[0].surf.bo,
      .pass_xr = ps->nrt && ps->rts[0].surf.bo && ps->rts[0].surf.format == MF_FORMAT_BGR10_XR,
      .pipeline_xr = p->nrt && p->rt_fmt[0] == MF_FORMAT_BGR10_XR,
      .reads_addresses = p->vs.info.reads_addresses || p->fs.info.reads_addresses,
#else
      .first_attached = attached, .pass_format = attached ? ps->rts[0].surf.format : 0,
      .pipeline_format = p->rt_fmt[0],
      .reads_addresses = {p->vs.info.reads_addresses, p->fs.info.reads_addresses},
#endif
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
#endif
   struct mfrp_draw_state step;
   struct rp_draw_context ctx;
   ctx.ps = ps;
   ctx.st = st;
   ctx.dr = dr;
   ctx.err = err;
   ctx.err_size = err_size;
   static const struct pectin_draw_ops ops = {
      .batch = rp_draw_batch, .perform = rp_draw_step, .limits = rp_draw_limits,
      .inputs = rp_draw_inputs,
      .tables = rp_draw_tables, .arena = rp_draw_arena,
      .attach = rp_draw_attach, .bindings = rp_draw_bindings, .targets = rp_draw_targets,
      .viewport = rp_draw_viewport, .counter = rp_draw_counter, .raster = rp_draw_raster,
      .slots = rp_draw_slots, .fixed = rp_draw_fixed,
      .split = rp_draw_split, .completion = &rp_completion_ops,
      .variants = &rp_variant_ops, .selection = rp_draw_selection,
      .log = logf_, .bind_texture = rp_draw_bind_texture, .used = rp_draw_used_storage,
      .release_tables = rp_release_draw_tables,
   };
   struct shadow_request request = {.pass = ps, .err = err, .err_size = err_size};
   const struct pectin_draw_recording recording = {
      .source = dr, .job = ps ? &ps->job : NULL, .draw = &ctx.draw, .jobs = ps ? &ps->njobs : NULL,
      .name = p ? p->name : NULL, .error = err, .size = err_size,
      .pipeline = p, .scratch = &ctx.work, .state = &ctx.st, .stencil = &step,
      .failed = ps ? &ps->failed : NULL, .writes = ps ? &ps->writes_memory : NULL,
   };
   return pectin_render_encode(recording, &ctx, &ops, &request, &shadow_ops);
}

#if 0 /* Retain the previous WindowServer draw bounds for upstream comparison. */
/* Consult exactly the bytes the GPU reads: arena uploads for setBytes,
 * otherwise a retained, uploaded WS mirror. Never inspect a live host binding. */
static const uint8_t *
rp_qc_input(const struct mf_bo *bo, uint32_t off, uint32_t need, mfrp_ws_lookup lookup, void *ctx)
{
   if (!bo)
      return NULL;
   size_t n = bo->size;
   const uint8_t *map = bo->map ? bo->map : lookup(ctx, bo->handle, bo->offset, &n);
   return map && off <= n && need <= n - off ? map + off : NULL;
}

struct rp_position_source {
   const uint8_t *vertices, *indices;
   uint32_t index_bytes, vertex_bytes;
};

/* Fetch only the referenced position. Padding and unused attributes can
 * be unwritten. An invalid index returns a position with non-unit w. */
static struct pectin_position
rp_read_position(const void *context, uint32_t i)
{
   const struct rp_position_source *source = context;
   uint32_t ix = i;
   if (source->indices) {
      ix = 0;
      memcpy(&ix, source->indices + i * source->index_bytes, source->index_bytes);
   }
   const uint32_t off = pectin_position_offset(ix, source->index_bytes, source->vertex_bytes);
   struct pectin_position pos = {0};
   if (off != UINT32_MAX)
      memcpy(&pos, source->vertices + off, sizeof(pos));
   return pos;
}

/* Keep a separate extent for each triangle in a list. A strip uses one
 * conservative extent. Coordinates refer to uploaded data, including indices. */
static bool
rp_cover_draw(struct mfrp_pass *ps, const struct rp_qc_bounds *q, mfrp_ws_lookup lookup, void *ctx)
{
   if (q->clip.x1) {
      mf_job_cover(&ps->job, &q->clip, 1, NULL, 0);
      return true;
   }
   if (!q->n)
      return false;
   const uint8_t *vp = rp_qc_input(q->vertex, q->voff, q->vertex_bytes, lookup, ctx);
   const uint8_t *mp = rp_qc_input(q->matrix, q->moff, sizeof(struct pectin_transform), lookup, ctx);
   const uint8_t *ip = rp_qc_input(q->index, q->ioff, q->index_bytes * q->n, lookup, ctx);
   if (!vp || !mp || (q->index_bytes && !ip))
      return false;
   struct pectin_transform transform;
   memcpy(&transform, mp, sizeof(transform));
   const struct rp_position_source source = {vp, ip, q->index_bytes, q->vertex_bytes};
   const struct pectin_coverage coverage = pectin_render_coverage(
      transform, ps->width, ps->height, q->n, q->strip, &source, rp_read_position);
   if (!coverage.count)
      return false;
   mf_job_cover(&ps->job, coverage.rects, coverage.count, NULL, 0);
   return true;
}

void
mfrp_ws_bound_draws(struct mfrp_pass *ps, mfrp_ws_lookup lookup, void *ctx)
{
   _Static_assert(RP_BOUND_DRAWS == 64, "Rust WindowServer draw limit");
   if (!ps || !lookup || ps->failed ||
       !pectin_can_bound(rp_job_shape(ps), ps->job.draw_count, ps->width, ps->height, ps->job.render_bbox_only))
      return;
   struct mf_job *job = &ps->job;
   job->tile_cover = true;
   for (unsigned i = 0; i < job->draw_count; ++i) {
      if (!rp_cover_draw(ps, &ps->qc[i], lookup, ctx)) {
         job->tile_cover = false;
         return;
      }
   }
   if (mf_perf_tracing())
      mf_perf_trace("Q%u/b%u,%u,%u,%u", job->draw_count, job->bb_x0, job->bb_y0, job->bb_x1, job->bb_y1);
}

#endif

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

static struct pectin_barrier
rp_lock_barrier(void *pass)
{
   struct mfrp_pass *ps = pass;
   pthread_mutex_lock(&g_lock);
   return (struct pectin_barrier){&ps->failed, &ps->barriers, &ps->job.draw_count, ps->prepare_split != NULL};
}

int
mfrp_pass_barrier(struct mfrp_pass *ps, char *err, size_t err_size)
{
#if 0 /* Rust rejects a missing pass before acquiring the compiler lock. */
   err[0] = 0;
   if (!ps) {
      snprintf(err, err_size, "barrier outside a render pass");
      return 0;
   }
   pthread_mutex_lock(&g_lock);
   struct rp_completion job = {.pass = ps, .reason = MF_RP_BARRIER, .err = err, .err_size = err_size};
#if 0 /* Rust records a successful split or marks the failed pass after callbacks return. */
   const uint32_t draws = ps->failed ? 0 : ps->job.draw_count;
   const uint8_t result = pectin_complete_barrier(ps->failed, draws, draws && ps->prepare_split,
                                                   &job, &rp_completion_ops);
   switch (result) {
   case RP_BARRIER_FAILED:
      snprintf(err, err_size, "barrier in a render pass that has failed");
      break;
   case RP_BARRIER_EMPTY: break;
   case RP_BARRIER_SPLIT: ps->barriers++; break;
   case RP_BARRIER_REJECTED: ps->failed = true; break;
   default: abort();
   }
   pthread_mutex_unlock(&g_lock);
   return result == RP_BARRIER_EMPTY || result == RP_BARRIER_SPLIT;
#else
   const bool ok = pectin_complete_barrier(&ps->failed, &ps->barriers, &ps->job.draw_count,
                                            ps->prepare_split != NULL, &job, &rp_completion_ops, err, err_size);
   pthread_mutex_unlock(&g_lock);
   return ok;
#endif
#endif
   struct rp_completion job = {.pass = ps, .reason = MF_RP_BARRIER, .err = err, .err_size = err_size};
   return pectin_complete_barrier(ps, &job, &rp_completion_ops, rp_lock_barrier, compiler_unlock, err, err_size);
}

int
mfrp_pass_set_zs_store(struct mfrp_pass *ps, uint8_t stencil, uint8_t store)
{
#if 0 /* Rust checks scratch ownership and updates both aspect pairs. */
   if (!ps || stencil > 1)
      return 0;
   const bool bound = store && ps->zs[stencil].surf.bo;
   if (!pectin_aspect_store(store, bound, bound && ps->zs_scratch[stencil]))
      return 0;
   ps->zs[stencil].store = ps->job.zs[stencil].store = store != 0;
   return 1;
#else
   return ps && pectin_set_aspect_store(&ps->zs, &ps->job.zs, &ps->zs_scratch, stencil, store);
#endif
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
#if 0 /* Rust reports invalid actions and unlocks after successful updates. */
   err[0] = 0;
#if 0 /* Rust validates before locking and updates the retained and active targets. */
   const bool bound = ps && index < ps->nrt && ps->rts[index].surf.bo;
   const struct pectin_pass_diagnostic reason =
      pectin_color_store(index, bound, resolve, bound && resolve && ps->resolve_surf[index].bo);
   if (reason.text[0]) {
      snprintf(err, err_size, "%s", reason.text);
      return 0;
   }
   pthread_mutex_lock(&g_lock);
   /* the pass's targets (later jobs) and its current job (stores are emitted at mf_job_end) */
   ps->rts[index].store = store != 0;
   if (resolve)
      ps->rts[index].resolve = ps->resolve_surf[index];
   else
      memset(&ps->rts[index].resolve, 0, sizeof(ps->rts[index].resolve));
   if (index < ps->job.nrt) {
      ps->job.rt[index].store = store != 0;
      /* (its BO joins the job's list when the store packet is emitted, mfv3d_cl.h) */
      ps->job.rt[index].resolve = ps->rts[index].resolve;
   }
#else
   const struct pectin_pass_diagnostic reason =
      pectin_set_color_store(ps ? ps->rts : NULL, ps ? ps->resolve_surf : NULL, ps ? ps->nrt : 0,
                             index, store, resolve, ps, rp_lock_colors);
   if (reason.text[0]) {
      snprintf(err, err_size, "%s", reason.text);
      return 0;
   }
#endif
   pthread_mutex_unlock(&g_lock);
   return 1;
#endif
   return pectin_set_color_store(ps ? ps->rts : NULL, ps ? ps->resolve_surf : NULL, ps ? ps->nrt : 0,
                                 index, store, resolve, ps, rp_lock_colors, compiler_unlock, err, err_size);
}

#if 0 /* Rust owns job completion and timing under the compiler lock. */
static void
rp_record_final(struct mfrp_pass *ps, uint64_t start, bool ok)
{
   const uint64_t ns = mf_perf_now_ns() - start;
   mf_perf_record_mfrp(ns, ok ? &ps->job : NULL, MF_RP_FINAL, ps->shared || ps->receipt ? in_flight_count : 0);
   if (mf_perf_tracing() && ps->rts[0].surf.bo) {
      mf_perf_trace("P%ux%u/h%u/d%u:%llu", ps->width, ps->height, ps->rts[0].surf.bo->handle,
                    ps->draws_done + ps->job.draw_count, (unsigned long long)(ns / 1000));
      /* The final job of this pass: RT0 load action, clip union, emitted/grid supertiles. */
      if (ok)
         mf_perf_trace("R%u/b%u,%u,%u,%u/s%u,%u", ps->job.rt[0].load,
                       ps->job.bb_x0, ps->job.bb_y0, ps->job.bb_x1, ps->job.bb_y1,
                       ps->job.perf_st_emit, ps->job.perf_st_grid);
   }
}

static void
rp_trace_final(struct mfrp_pass *ps, uint64_t ns, bool ok)
{
   if (ps->rts[0].surf.bo) {
      mf_perf_trace("P%ux%u/h%u/d%u:%llu", ps->width, ps->height, ps->rts[0].surf.bo->handle,
                    ps->draws_done + ps->job.draw_count, (unsigned long long)(ns / 1000));
      /* The final job of this pass: RT0 load action, clip union, emitted/grid supertiles. */
      if (ok)
         mf_perf_trace("R%u/b%u,%u,%u,%u/s%u,%u", ps->job.rt[0].load,
                       ps->job.bb_x0, ps->job.bb_y0, ps->job.bb_x1, ps->job.bb_y1,
                       ps->job.perf_st_emit, ps->job.perf_st_grid);
   }
}
#endif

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

#if 0 /* Rust reuses the retained targets after each split. */
static bool
rp_restart(void *data, const struct mf_rt_target *colors)
{
   const struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   if (!rp_job_begin_targets(ps, true, colors)) {
      snprintf(job->err, job->err_size, "render job set-up failed (%ux%u, %u targets)", ps->width, ps->height, ps->nrt);
      return false;
   }
   return true;
}

#else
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
#endif

static struct pectin_depth
rp_depth_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
#if 0 /* Rust selects stored, non-scratch targets and suppresses duplicate invalidations. */
   const struct mf_zs_target *zs = ps->job.zs;
   return (struct pectin_depth){
      .store = zs[0].store | (zs[1].store << 1),
      .scratch = (ps->zs_scratch[0] != NULL) | ((ps->zs_scratch[1] != NULL) << 1),
      .same = zs[0].surf.bo == zs[1].surf.bo,
   };
}

static struct pectin_invalidation
rp_cache_target(void *data, uint32_t index, bool depth_stencil)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   if (depth_stencil)
      return (struct pectin_invalidation){ps->job.zs[index].surf.bo->handle, 0};
   return (struct pectin_invalidation){ps->rts[index].surf.bo->handle, ps->output.sid};
}
#else
   return (struct pectin_depth){ps->job.zs, ps->zs_scratch};
}
#endif

#if 0 /* Rust handles completion diagnostics before restarting a split. */
static bool
rp_finish_step(void *data, uint8_t step)
{
   struct rp_completion *job = data;
   struct mfrp_pass *ps = job->pass;
   switch (step) {
#if 0 /* Rust snapshots split counts before preparing mirrors. */
   case RP_PRESERVE_TARGETS:
      /* Splits report the counts before preparation and encoding. */
      job->draws = ps->job.draw_count;
      job->bos = ps->job.bo_count;
      return true;
#endif
   case RP_PREPARE_MIRRORS:
      ps->prepare_split(ps->prepare_ctx);
      return true;
#if 0 /* Rust owns job completion and timing under the compiler lock. */
   case RP_COPY_SHADOWS:
      job->start = mf_perf_now_ns();
      return true;
   case RP_ENCODE: {
      const bool split = job->reason != MF_RP_FINAL;
      if ((split && ps->job.failed) || !mf_job_end(&ps->job, &job->commands)) {
         snprintf(job->err, job->err_size, "render job encoding failed (%u BOs)", split ? job->bos : ps->job.bo_count);
         return false;
      }
      return true;
   }
#else
   case RP_ENCODE:
#if 0 /* Rust selects the final or split buffer count for this failure. */
      snprintf(job->err, job->err_size, "render job encoding failed (%u BOs)",
               job->reason == MF_RP_FINAL ? ps->job.bo_count : job->bos);
#else
      snprintf(job->err, job->err_size, "render job encoding failed (%u BOs)", job->bos);
#endif
      return false;
#endif
   case RP_SUBMIT:
      snprintf(job->err, job->err_size, "render job submit failed (kr 0x%x)", rp_last_kr());
      return false;
   case RP_VISIBILITY:
      snprintf(job->err, job->err_size, "visibility results could not be read back");
      return false;
#if 0 /* Rust owns job completion and timing under the compiler lock. */
   case RP_RECORD_SPLIT:
      mf_perf_record_mfrp(mf_perf_now_ns() - job->start, &ps->job, job->reason, 0);
      ps->gpu_us += rp_last_job_us();
      ps->draws_done += job->draws;
      return true;
#if 0 /* Rust handles cache invalidation and pin release before restarting. */
   case RP_INVALIDATE_COLORS:
      for (uint32_t i = 0; i < ps->nrt; i++)
         if (ps->rts[i].surf.bo)
            shadow_cache_invalidate_locked(ps->rts[i].surf.bo->handle, ps->output.sid);
      return true;
   case RP_RELEASE_SHADOWS:
      rp_release_shadows_locked(ps);
      return true;
#endif
#endif
   case RP_RESTART:
      logf_("mfrp: pass %ux%u split: job %u ran %u draws, %u BOs", ps->width, ps->height, ps->njobs,
            job->draws, job->bos);
#if 0 /* Rust owns job completion and timing under the compiler lock. */
      mf_job_destroy(&ps->job);
      return true;
   case RP_PUBLISH_TIME:
      if (!ps->shared && !ps->receipt) ps->gpu_us += rp_last_job_us();
      if (job->gpu_us)
         *job->gpu_us = ps->gpu_us;
      return true;
#else
      return true;
#endif
#if 0 /* Rust selects storage or invalidation for each final color target. */
   case RP_CACHE_COLORS:
      for (uint32_t i = 0; i < ps->nrt; i++) {
         const struct mf_rt_target *rt = &ps->rts[i];
         if (!rt->surf.bo || !rt->store)
            continue;
         if (pectin_keep_mip(rp_job_shape(ps), job->root != NULL, ps->failed, rt->resolve.bo != NULL))
            shadow_cache_store_mip_locked(&rt->surf, job->root, job->next_gen);
         else
            shadow_cache_invalidate_locked(rt->surf.bo->handle, ps->output.sid);
      }
      return true;
#endif

#if 0 /* Rust writes both final events after recording the elapsed time. */
   case RP_RECORD_FINAL:
   case RP_RECORD_FAILURE:
      rp_record_final(ps, job->start, step == RP_RECORD_FINAL);
      return true;
#endif
   default: abort();
   }
}
#endif
static void
rp_prepare_mirrors(struct mfrp_pass *ps)
{
   ps->prepare_split(ps->prepare_ctx);
}

static const struct pectin_completion_ops rp_completion_ops = {
   .last_us = rp_last_job_us, .last_status = rp_last_kr, .log = logf_,
   .prepare = rp_prepare_mirrors, .copies = { .status = rp_copy_status, .reader = rp_copy_reader },
#ifdef PECTIN_COMPILER_COMPARISON
   .submit = rp_submit_step,
#else
   .submit = rp_in_flight,
#endif
   .share = rp_share_state, .queue = rp_queue_state, .pending = &rp_pending_ops, .recording = rp_recording,
   .publish = rp_publish_submission,
   .preserve = rp_preserve, .targets = rp_job_targets,
   .colors = rp_color_state, .mip = rp_cache_mip,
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
#if 0 /* Rust reports and retires an unqueued pass under the same lock. */
   const bool queued = ps->shared || ps->receipt;
   logf_("mfrp: pass %ux%u, %u draws in %u job(s), %u BOs in the last: %s (%llu us)", ps->width, ps->height,
         ps->draws_done + ps->job.draw_count, ps->njobs, ps->job.bo_count, ok ? "done" : err,
         (unsigned long long)ps->gpu_us);
   if (!queued) rp_pass_free_locked(ps);
#endif
   pthread_mutex_unlock(&g_lock);
   return ok;
}
