/* Native Mesa, pthread and Metal compiler adapters for the Rust renderer.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. The inclusion fixtures at
 * 0666e381 used a second copy. Keep their access to private records and hooks
 * under PECTIN_COMPILER_COMPARISON, sharing the actual locks and device. */
#include "mfcs.h"
#include "mfcs_dispatch.h"
#include "mfcs_pass.h"
#include "mfcs_render.h"
#include "mfcs_shadow.h"
#include "mfcs_texture.h"
#include "tile_pass.h"

#include <pthread.h>
#include <pthread/qos.h>
#ifdef PECTIN_CONFIG_TEST
#include <mach/mach.h>
#endif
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
#if defined(PECTIN_PIPELINE_TEST) && defined(PECTIN_COMPILER_COMPARISON)
#include "broadcom/compiler/v3d_compiler.h"
#endif
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_serialize.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_control_flow.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/blend.h"
#include "util/box.h"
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
static const struct pectin_render_queue rp_queue = { .device = &g_dev, .client = &g_kio_used };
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
   uint32_t tex_swz[MFCS_MAX_TEXTURES];  /* normalized read swizzle, zero for identity */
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

#include "resource_pass.h"

struct mfcs_pipeline *
mfcs_pipeline_create(const void *bitcode, size_t size, const char *name,
                     const struct mf_air_constants *constants, char *err, size_t err_size)
{
   return mfcs_pipeline_create_linked(bitcode, size, name, constants, NULL, 0, err, err_size);
}

struct cs_creation {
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
   return pipeline_create(bitcode, size, name, (struct pectin_cs_constants){ .packed = constants },
                          linked, linked_count, false, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_opencl(const void *bitcode, size_t size, const char *name, char *err, size_t err_size)
{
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
   const struct pectin_cs_constants constants = { .set = fc_set, .values = fc_val };
   return pipeline_create(bitcode, size, name, constants, NULL, 0, false, err, err_size);
}

struct mfcs_pipeline *
mfcs_pipeline_create_raw(const void *bitcode, size_t size, const char *name,
                         const uint64_t fc_set[2], const uint8_t fc_bytes[128][16],
                         char *err, size_t err_size)
{
   const struct pectin_cs_constants constants = { .set = fc_set, .values = fc_bytes, .raw = true };
   return pipeline_create(bitcode, size, name, constants, NULL, 0, false, err, err_size);
}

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

uint32_t
mfcs_pipeline_static_shared(const struct mfcs_pipeline *p)
{
   return p ? p->tmpl->info.shared_size : 0;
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
   /* Normalized swizzle for memory reads and samples, zero for identity.
    * TMU reads get the swizzle in the texture state. */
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

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Keep Mesa's inline builders, shader ownership and cursor storage here.
 * The Rust workload supplies the operands and compares serialized graphs. */
struct pectin_texture_fixture {
   nir_builder builder;
   struct pectin_nir_cursor cursor;
};

_Static_assert(nir_tex_src_coord == 0 && nir_tex_src_comparator == 2 && nir_tex_src_offset == 3 &&
               nir_tex_src_bias == 4 && nir_tex_src_lod == 5 && nir_tex_src_min_lod == 6 &&
               nir_tex_src_ms_index == 9 && nir_tex_src_ddx == 11 && nir_tex_src_ddy == 12,
               "memory texture operands");
_Static_assert(GLSL_SAMPLER_DIM_MS == 8 && nir_type_float16 == 144 && nir_texop_texture_samples == 12,
               "TMU probe fields");

struct pectin_nir_alu
pectin_texture_fixture_create(const char *name, bool fragment)
{
   struct pectin_texture_fixture *fixture = calloc(1, sizeof(*fixture));
   if (!fixture)
      abort();
   fixture->builder = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_COMPUTE,
                                                      mf_nir_options(&g_dev), "%s", name);
   return nir_alu_builder(&fixture->builder);
}

nir_shader *
pectin_texture_fixture_shader(nir_builder *b, const char *label)
{
   if (label)
      nir_validate_shader(b->shader, label);
   return b->shader;
}

void
pectin_texture_fixture_destroy(nir_builder *b)
{
   ralloc_free(b->shader);
   free(b);
}

nir_def *
pectin_texture_fixture_undef(nir_builder *b, unsigned count)
{
   return nir_undef(b, count, 32);
}

nir_tex_instr *
pectin_texture_fixture_tex(nir_builder *b, uint32_t opcode, uint32_t dim, bool array, bool shadow,
                           uint32_t slot, uint32_t sampler, uint32_t type, uint32_t coords, uint32_t component,
                           unsigned capacity)
{
   nir_tex_instr *tex = nir_tex_instr_create(b->shader, capacity);
   tex->num_srcs = 0;
   tex->op = opcode;
   tex->sampler_dim = dim;
   tex->is_array = array;
   tex->is_shadow = shadow;
   tex->texture_index = slot;
   tex->sampler_index = sampler;
   tex->dest_type = type;
   tex->coord_components = coords;
   tex->component = component;
   return tex;
}

void
pectin_texture_fixture_source(nir_tex_instr *tex, uint32_t source, nir_def *value)
{
   tex->src[tex->num_srcs++] = nir_tex_src_for_ssa(source, value);
}

struct pectin_sample_info
pectin_texture_fixture_info(const nir_tex_instr *tex)
{
   return sample_info(tex);
}

struct pectin_sample_sources
pectin_texture_fixture_sources(nir_builder *b, nir_tex_instr *tex, bool comparison, bool level, bool bias)
{
   return sample_sources(b, tex, comparison, level, bias);
}

nir_instr *
pectin_texture_fixture_insert(nir_builder *b, nir_tex_instr *tex, uint32_t count)
{
   nir_def_init(&tex->instr, &tex->def, count, 32);
   nir_builder_instr_insert(b, &tex->instr);
   nir_mov(b, &tex->def);
   return &tex->instr;
}

nir_instr *
pectin_texture_fixture_store(nir_builder *b, uint32_t dim, bool array, uint32_t type, nir_def *index,
                             nir_def *coord, nir_def *sample, nir_def *value, nir_def *lod)
{
   enum pipe_format format = type == nir_type_float32 ? PIPE_FORMAT_R32G32B32A32_FLOAT :
                             type == nir_type_int32 ? PIPE_FORMAT_R32G32B32A32_SINT : PIPE_FORMAT_R32G32B32A32_UINT;
   return &nir_image_store(b, index, coord, sample, value, lod, .image_dim = dim, .image_array = array,
                            .format = format, .src_type = type)->instr;
}

pectin_next_texture
pectin_texture_fixture_next(void)
{
   return next_texture;
}

/* These probes call nir_shader_instructions_pass directly, outside the
 * NIR_PASS debug envelope. Unsupported inputs are part of TMU dispatch. */
static bool
texture_fixture_finish(struct pectin_nir_cursor *cursor)
{
   return cursor->progress;
}

void
pectin_texture_fixture_begin(nir_builder *b, struct pectin_nir_pass *pass)
{
   struct pectin_texture_fixture *fixture = (struct pectin_texture_fixture *)b;
   static const struct pectin_nir_ops ops = {
      .next = pectin_nir_next, .finish = texture_fixture_finish, .textures = &texture_ops,
   };
   fixture->cursor = (struct pectin_nir_cursor){.shader = b->shader, .preserved = nir_metadata_none};
   *pass = (struct pectin_nir_pass){&fixture->cursor, &ops, nir_alu_builder(&fixture->cursor.builder), &texture_ops};
}

void
pectin_texture_fixture_before(nir_builder *b, nir_instr *instr)
{
   b->cursor = nir_before_instr(instr);
}

void
pectin_texture_fixture_replace(nir_instr *instr, nir_def *result)
{
   if (result)
      nir_def_rewrite_uses(&nir_instr_as_tex(instr)->def, result);
   nir_instr_remove(instr);
}
#endif

/* ---- Parallel workgroup imageblock slice flush ----------------------------
 * Apple QuartzCore AIR calls air.write_imageblock_slice_to_texture_2d inside a
 * single-thread `if (tid == 0)` guard (on Apple silicon that is a 1-instruction
 * tile DMA). Lowering it serially on thread 0 leaves 255/256 V3D threads idle
 * while 1 thread issues 1,024+ sequential shared-memory reads and DRAM writes.
 *
 * Instead:
 *   1. Hoisting runs before coarsening for unbounded workgroups
 *      to lift each deferred flush (image_store with GLSL_SAMPLER_DIM_SUBPASS)
 *      out of its workgroup-uniform `if (tid == 0)` guard (directly unwrapping
 *      pure thread-0 guards with zero shared-memory overhead, or falling back
 *      to a 48-byte shared mailbox for general guarded flushes) and brackets it
 *      with workgroup barriers whenever not already present.
 *   2. Coarsening treats marked flushes (ACCESS_COHERENT) as workgroup-
 *      collective operations outside any virtual-thread `k` loop.
 *   3. Flush lowering runs after coarsening with the exact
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

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Mesa inline builders and shader fields used by the offline compute probes. */
nir_def *pectin_fixture_local_index(nir_builder *b) { return nir_load_local_invocation_index(b); }
nir_def *pectin_fixture_local_id(nir_builder *b) { return nir_load_local_invocation_id(b); }
nir_def *pectin_fixture_group_id(nir_builder *b) { return nir_load_workgroup_id(b); }
void pectin_fixture_push_else(nir_builder *b, nir_if *guard) { nir_push_else(b, guard); }
void pectin_fixture_pop_if(nir_builder *b, nir_if *guard) { nir_pop_if(b, guard); }
void pectin_fixture_push_loop(nir_builder *b) { nir_push_loop(b); }
void pectin_fixture_break(nir_builder *b) { nir_jump(b, nir_jump_break); }
void pectin_fixture_pop_loop(nir_builder *b) { nir_pop_loop(b, NULL); }
void pectin_fixture_return(nir_builder *b) { nir_jump(b, nir_jump_return); }
void pectin_fixture_barrier(nir_builder *b) { emit_wg_shared_barrier(b); }
void pectin_fixture_shared(nir_builder *b, uint32_t size) { b->shader->info.shared_size = size; }
uint32_t pectin_fixture_shared_size(nir_builder *b) { return b->shader->info.shared_size; }
nir_def *pectin_fixture_phi(nir_builder *b, nir_def *x, nir_def *y) { return nir_if_phi(b, x, y); }
nir_def *pectin_fixture_eq(nir_builder *b, nir_def *x, nir_def *y) { return nir_ieq(b, x, y); }
nir_def *pectin_fixture_ne_zero(nir_builder *b, nir_def *x) { return nir_ine_imm(b, x, 0); }
nir_def *pectin_fixture_u8_to_u32(nir_builder *b, nir_def *x) { return nir_u2u32(b, nir_u2u8(b, x)); }
nir_def *pectin_fixture_i16_to_i32(nir_builder *b, nir_def *x) { return nir_i2i32(b, nir_i2i16(b, x)); }

void
pectin_fixture_store_shared(nir_builder *b, nir_def *value, nir_def *address)
{
   nir_store_shared(b, value, address, .align_mul = 4, .write_mask = 1);
}
#endif

#ifdef PECTIN_TEXTURE_TEST
/* Native tags for the original render target and TMU comparisons. */
_Static_assert(MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_RGBA8_UNORM == 1 && MF_FORMAT_R32_UINT == 2,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA16F == 3 && MF_FORMAT_R8_UINT == 4 && MF_FORMAT_RG16F == 8,
               "texture format tags");
_Static_assert(MF_FORMAT_R16F == 9 && MF_FORMAT_RGBA32F == 10 && MF_FORMAT_RG32F == 11,
               "texture format tags");
_Static_assert(MF_FORMAT_R32F == 12 && MF_FORMAT_R8_UNORM == 13 && MF_FORMAT_RG8_UNORM == 14,
               "texture format tags");
_Static_assert(MF_FORMAT_RGB10A2_UNORM == 15 && MF_FORMAT_RGBA8_SRGB == 16 && MF_FORMAT_BGRA8_SRGB == 17,
               "texture format tags");
_Static_assert(MF_FORMAT_RG16_UINT == 18 && MF_FORMAT_BGR10_XR == 19 && MF_FORMAT_BGR10A2_UNORM == 20,
               "texture format tags");
_Static_assert(MF_FORMAT_RG11B10F == 22 && MF_FORMAT_RGB565 == 23 && MF_FORMAT_RGBA4 == 24,
               "texture format tags");
_Static_assert(MF_FORMAT_RGB5A1 == 25 && MF_FORMAT_BGR5A1 == 26 && MF_FORMAT_R8_SINT == 27,
               "texture format tags");
_Static_assert(MF_FORMAT_RG8_UINT == 28 && MF_FORMAT_RG8_SINT == 29 && MF_FORMAT_RGBA8_UINT == 30,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA8_SINT == 31 && MF_FORMAT_R16_UINT == 32 && MF_FORMAT_R16_SINT == 33,
               "texture format tags");
_Static_assert(MF_FORMAT_RG16_SINT == 34 && MF_FORMAT_RGBA16_UINT == 35 && MF_FORMAT_RGBA16_SINT == 36,
               "texture format tags");
_Static_assert(MF_FORMAT_R32_SINT == 37 && MF_FORMAT_RG32_UINT == 38 && MF_FORMAT_RG32_SINT == 39,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA32_UINT == 40 && MF_FORMAT_RGBA32_SINT == 41 && MF_FORMAT_RGB10A2_UINT == 42,
               "texture format tags");
_Static_assert(MF_FORMAT_R16_UNORM == 43 && MF_FORMAT_RG16_UNORM == 44 && MF_FORMAT_RGBA16_UNORM == 45,
               "texture format tags");
_Static_assert(MF_FORMAT_R16_SNORM == 46 && MF_FORMAT_RG16_SNORM == 47 && MF_FORMAT_RGBA16_SNORM == 48,
               "texture format tags");
_Static_assert(MF_FORMAT_R8_SNORM == 49 && MF_FORMAT_RG8_SNORM == 50 && MF_FORMAT_RGBA8_SNORM == 51,
               "texture format tags");
_Static_assert(MF_FORMAT_BC1 == 52 && MF_FORMAT_RGB9E5 == 58 && MF_FORMAT_ETC2_RGB8 == 59,
               "texture format tags");
_Static_assert(MF_FORMAT_ASTC_4X4 == 69 && MF_FORMAT_ASTC_4X4_SRGB == 83,
               "texture format tags");
_Static_assert(MFCS_SWIZZLE_IDENTITY == 0x05040302u && MFCS_ADDR_CLAMP_EDGE == 0 &&
               MFCS_ADDR_MIRROR_CLAMP_EDGE == 1 && MFCS_ADDR_REPEAT == 2 && MFCS_ADDR_MIRROR_REPEAT == 3 &&
               MFCS_ADDR_CLAMP_ZERO == 4 && MFCS_ADDR_CLAMP_BORDER == 5, "sampler and swizzle tags");

unsigned
pectin_fixture_merge_sources(nir_builder *b, unsigned *predecessors)
{
   *predecessors = 0;
   nir_foreach_block(block, nir_shader_get_entrypoint(b->shader)) {
      nir_phi_instr *phi = nir_first_phi_in_block(block);
      if (!phi)
         continue;
      *predecessors = nir_block_num_preds(block);
      unsigned live = 0;
      nir_foreach_pred(pred, block) {
         nir_phi_src *src = nir_phi_get_src_from_block(phi, pred);
         if (src && src->src.ssa)
            ++live;
      }
      return live;
   }
   return 0;
}
#endif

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
   struct variant *v;
   nir_shader *s;
   struct lower_ctx lc;
   uint32_t tex32;
   struct cs_scan scan;
   char *err;
   size_t err_size;
};

#include "compute_pass.h"

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Retain native storage for the same private workgroup passes as the
 * production compiler. The fixture owns its shader independently. */
const struct pectin_cs_passes *
pectin_fixture_passes(void)
{
   return &cs_passes;
}

bool
pectin_fixture_cleanup(void *shader, uint8_t pass)
{
   return cs_cleanup_pass(shader, pass);
}

void *
pectin_fixture_job(nir_shader *s)
{
   struct fixture_job {
      struct variant_context context;
      struct mfcs_pipeline pipeline;
   } *job = calloc(1, sizeof(*job));
   if (!job)
      abort();
   job->context.s = s;
   job->context.p = &job->pipeline;
   return &job->context;
}

void
pectin_fixture_job_free(void *job)
{
   free(job);
}
#endif

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
struct pectin_nir_alu
pectin_fixture_clone(nir_builder *source)
{
   struct pectin_texture_fixture *fixture = calloc(1, sizeof(*fixture));
   if (!fixture)
      abort();
   nir_shader *s = nir_shader_clone(NULL, source->shader);
   fixture->builder = nir_builder_create(nir_shader_get_entrypoint(s));
   return nir_alu_builder(&fixture->builder);
}

const uint32_t *
pectin_fixture_slices(uint32_t *formats)
{
   /* Project Mesa's named formats independently of the AIR producer table. */
   static const uint32_t expected[] = {
      PIPE_FORMAT_R16_UINT, PIPE_FORMAT_R16G16_UINT, PIPE_FORMAT_R16G16B16_UINT, PIPE_FORMAT_R16G16B16A16_UINT,
      PIPE_FORMAT_R32_UINT, PIPE_FORMAT_R32G32_UINT, PIPE_FORMAT_R32G32B32_UINT, PIPE_FORMAT_R32G32B32A32_UINT,
      PIPE_FORMAT_R16_FLOAT, PIPE_FORMAT_R16G16_FLOAT, PIPE_FORMAT_R16G16B16_FLOAT, PIPE_FORMAT_R16G16B16A16_FLOAT,
      PIPE_FORMAT_R32_FLOAT, PIPE_FORMAT_R32G32_FLOAT, PIPE_FORMAT_R32G32B32_FLOAT, PIPE_FORMAT_R32G32B32A32_FLOAT,
      PIPE_FORMAT_R8G8B8A8_UNORM,
   };
   _Static_assert(sizeof(ib_slice_formats) == 16 * sizeof(uint32_t) &&
                  sizeof(expected) == 17 * sizeof(uint32_t), "imageblock fixture formats");
   memcpy(formats, ib_slice_formats, sizeof(ib_slice_formats));
   return expected;
}

void
pectin_fixture_setup(nir_builder *b, unsigned shared, unsigned physical)
{
   b->shader->info.shared_size = shared;
   b->shader->info.workgroup_size[0] = physical;
   b->shader->info.workgroup_size[1] = b->shader->info.workgroup_size[2] = 1;
}

nir_def *
pectin_fixture_imageblock_setup(nir_builder *b, unsigned shared, unsigned physical)
{
   pectin_fixture_setup(b, shared, physical);
   return nir_load_workgroup_id(b);
}

void
pectin_fixture_imageblock_store(nir_builder *b, nir_def *slot, nir_def *dst, nir_def *member,
                                nir_def *origin, nir_def *lod, unsigned format, bool coherent)
{
   nir_image_store(b, slot, dst, member, origin, lod, .image_dim = GLSL_SAMPLER_DIM_SUBPASS,
                   .format = format, .src_type = nir_type_uint32, .access = coherent ? ACCESS_COHERENT : 0);
}

void
pectin_fixture_flush(void *job, const uint8_t *formats, unsigned width, unsigned base, unsigned pixel_bytes,
                     char *error, size_t size)
{
   struct variant_context *ctx = job;
   ctx->p->info.imageblock_shared_base = base;
   ctx->p->info.imageblock_pixel_bytes = pixel_bytes;
   ctx->lc = (struct lower_ctx){.tex_fmt = formats, .ib_w = width, .err = error, .err_size = size};
}

bool
pectin_fixture_flush_failed(void *job)
{
   return ((struct variant_context *)job)->lc.failed;
}
#endif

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
   .function = cs_next_function, .access = cs_next_access, .release = ralloc_free, .index = cs_access_index,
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

static const struct pectin_cs_cache_ops cs_cache_ops = {
   .inspect = cs_inspect_variant, .allocate = cs_allocate_variant, .describe = cs_describe_variant,
   .apply = apply_variant_step, .cleanup = cs_cleanup_pass, .analysis = &cs_analysis, .passes = &cs_passes,
   .target = cs_compile_target, .open = cs_open_pass, .lower = cs_lower_variant, .log = logf_,
};

static struct pectin_cs_request
cs_request(struct variant_context *ctx, struct mfcs_pipeline *p, const struct variant_key *key,
           char *err, size_t err_size, struct variant **output)
{
   *ctx = (struct variant_context){.p = p, .key = key, .err = err, .err_size = err_size};
   return (struct pectin_cs_request){
      .context = ctx, .current = &ctx->v, .output = output, .head = &p->variants, .count = &p->nvariants,
      .name = p->name, .error = err, .capacity = err_size, .failed = &ctx->lc.failed,
      .exact = p->exact_tex_mask, .writes = p->usage.tex_write_mask,
   };
}

#if defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Inline Mesa inputs for the shared workgroup scenarios. */
_Static_assert(V3D_MAX_WG == 256, "workgroup fixture size");

const struct wg_operations *
pectin_fixture_workgroup(void)
{
   return &wg_ops;
}

nir_def *
pectin_fixture_load_ubo(nir_builder *b, unsigned width, nir_def *index, nir_def *address, unsigned alignment)
{
   return nir_load_ubo(b, width, 32, index, address, .align_mul = alignment, .range_base = 0, .range = 4 * width);
}

nir_def *pectin_fixture_global_id(nir_builder *b, unsigned bits) { return nir_load_global_invocation_id(b, bits); }
nir_def *pectin_fixture_group_size(nir_builder *b) { return nir_load_workgroup_size(b); }
nir_def *pectin_fixture_group_count(nir_builder *b) { return nir_load_num_workgroups(b); }
nir_def *pectin_fixture_subgroup_id(nir_builder *b) { return nir_load_subgroup_id(b); }
nir_def *pectin_fixture_subgroup_count(nir_builder *b) { return nir_load_num_subgroups(b); }
nir_def *pectin_fixture_half(nir_builder *b, nir_def *x) { return nir_u2u16(b, x); }
nir_def *pectin_fixture_uge(nir_builder *b, nir_def *x, nir_def *y) { return nir_uge(b, x, y); }
nir_def *pectin_fixture_uge_imm(nir_builder *b, nir_def *x, uint64_t y) { return nir_uge_imm(b, x, y); }

void
pectin_fixture_store_vector(nir_builder *b, nir_def *value, nir_def *address, unsigned alignment)
{
   nir_store_shared(b, value, address, .align_mul = alignment, .write_mask = nir_component_mask(value->num_components));
}

nir_variable *
pectin_fixture_array(nir_builder *b, unsigned count)
{
   return nir_local_variable_create(b->impl, glsl_array_type(glsl_uint_type(), count, 0), "array");
}

void
pectin_fixture_array_store(nir_builder *b, nir_variable *var, nir_def *index, nir_def *value)
{
   nir_store_array_var(b, var, index, value, 1);
}

nir_def *
pectin_fixture_array_load(nir_builder *b, nir_variable *var, nir_def *index)
{
   return nir_load_array_var(b, var, index);
}

nir_variable *
pectin_fixture_iteration(nir_builder *b)
{
   return nir_local_variable_create(b->impl, glsl_uint_type(), "iteration");
}

nir_def *pectin_fixture_load_var(nir_builder *b, nir_variable *var) { return nir_load_var(b, var); }
void pectin_fixture_store_var(nir_builder *b, nir_variable *var, nir_def *value) { nir_store_var(b, var, value, 1); }

void
pectin_fixture_memory_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_NONE, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}
#endif

#ifdef PECTIN_COARSEN_TEST
_Static_assert(offsetof(nir_if, cf_node) == 0 && offsetof(nir_loop, cf_node) == 0,
               "coarsening reference reopens the guarded or unguarded loop body");

bool
pectin_fixture_arm_jumps(nir_cf_node *node, bool alternate)
{
   nir_if *branch = nir_cf_node_as_if(node);
   nir_block *last = alternate ? nir_if_last_else_block(branch) : nir_if_last_then_block(branch);
   return nir_block_ends_in_jump(last);
}

/* Lend the actual scan cursors and usage field. Divergence owns a private
 * clone, released by the Rust driver before this creation job is freed. */
const struct pectin_cs_analysis *
pectin_fixture_analysis(void)
{
   return &cs_analysis;
}

struct cs_creation *
pectin_fixture_scan(nir_shader *shader, struct pectin_cs_usage **usage)
{
   struct scan_job {
      struct cs_creation creation;
      struct mfcs_pipeline pipeline;
   } *job = calloc(1, sizeof(*job));
   if (!job)
      abort();
   job->creation.pipeline = &job->pipeline;
   job->pipeline.tmpl = shader;
   *usage = &job->pipeline.usage;
   return &job->creation;
}

struct cs_scan_source
pectin_fixture_divergence(struct cs_creation *job)
{
   return cs_clone_for_divergence(&job->scan, job->pipeline->tmpl);
}
#endif

#ifdef PECTIN_VARIANT_TEST
/* Pair each isolated cache with stationary storage for its request. The
 * offline workload supplies its own template, key and compile operation. */
struct pectin_variant_job {
   struct mfcs_pipeline pipeline;
   struct variant_context context;
};

struct mfcs_pipeline *
pectin_variant_new(nir_shader *shader, uint32_t buffers, uint32_t base, uint32_t bytes, uint32_t exact)
{
   struct pectin_variant_job *job = calloc(1, sizeof(*job));
   if (!job)
      abort();
   job->pipeline = (struct mfcs_pipeline){
      .tmpl = shader, .exact_tex_mask = exact,
      .info = {.tg_buffer_mask = buffers, .imageblock_shared_base = base, .imageblock_pixel_bytes = bytes},
   };
   return &job->pipeline;
}

struct pectin_cs_request
pectin_variant_request(struct mfcs_pipeline *p, const struct variant_key *key, char *err,
                       size_t err_size, struct variant **output)
{
   return cs_request(&((struct pectin_variant_job *)p)->context, p, key, err, err_size, output);
}

const struct pectin_cs_cache_ops *
pectin_variant_ops(void)
{
   return &cs_cache_ops;
}

/* The reference reads the lowering result directly and mutates the
 * original shader fields independently of the dispatch step adapter. */
struct pectin_cs_fixture_fields {
   nir_shader *shader;
   uint32_t *shared;
   uint16_t (*physical)[3];
   bool *uneven;
   const uint32_t *mask;
   bool flush;
   uint32_t buffers, base, pixel_bytes;
};
_Static_assert(sizeof(struct pectin_cs_fixture_fields) == 56 && _Alignof(struct pectin_cs_fixture_fields) == 8 &&
               offsetof(struct pectin_cs_fixture_fields, shader) == 0 && offsetof(struct pectin_cs_fixture_fields, shared) == 8 &&
               offsetof(struct pectin_cs_fixture_fields, physical) == 16 && offsetof(struct pectin_cs_fixture_fields, uneven) == 24 &&
               offsetof(struct pectin_cs_fixture_fields, mask) == 32 && offsetof(struct pectin_cs_fixture_fields, flush) == 40 &&
               offsetof(struct pectin_cs_fixture_fields, buffers) == 44 && offsetof(struct pectin_cs_fixture_fields, base) == 48 &&
               offsetof(struct pectin_cs_fixture_fields, pixel_bytes) == 52, "variant reference fields");

struct pectin_cs_fixture_fields
pectin_cs_fixture_fields(struct variant_context *ctx)
{
   const struct mf_air_info *info = &ctx->p->info;
   return (struct pectin_cs_fixture_fields){
      ctx->s, &ctx->s->info.shared_size, &ctx->s->info.workgroup_size, &ctx->v->uneven, &ctx->tex32,
      ctx->lc.has_ib_flush, info->tg_buffer_mask, info->imageblock_shared_base, info->imageblock_pixel_bytes,
   };
}

void
pectin_variant_explicit(nir_shader *s)
{
   s->info.shared_memory_explicit_layout = true;
}

struct pectin_variant_state {
   struct rp_unit units[MF_CS_MAX_TEXTURES];
   struct compute_fetches fetches;
   uint32_t count;
   bool uneven;
};
_Static_assert(sizeof(struct pectin_variant_state) == 48 && sizeof(struct rp_unit) == 2 &&
               offsetof(struct pectin_variant_state, fetches) == 32 &&
               offsetof(struct pectin_variant_state, count) == 40 &&
               offsetof(struct pectin_variant_state, uneven) == 44, "variant observations");

struct pectin_variant_state
pectin_variant_state(const struct variant *v)
{
   struct pectin_variant_state state = {.fetches = v->fetches, .count = v->nunits, .uneven = v->uneven};
   memcpy(state.units, v->units, sizeof(state.units));
   return state;
}

struct variant *
pectin_variant_head(const struct mfcs_pipeline *p, uint32_t *count)
{
   *count = p->nvariants;
   return p->variants;
}

_Static_assert(CS_PARAM_TG == 4384 && PIPE_FORMAT_R16G16_FLOAT == 54 && nir_type_float32 == 160,
               "threadgroup offsets and imageblock format");

void
pectin_variant_store(nir_builder *b, nir_def *value, nir_def *index, nir_def *address, unsigned mask)
{
   nir_store_ssbo(b, value, index, address, .align_mul = 4, .write_mask = mask);
}

nir_def *
pectin_variant_read(nir_builder *b, unsigned count, unsigned bits, nir_def *address,
                    unsigned base, unsigned alignment, unsigned offset)
{
   return nir_load_shared(b, count, bits, address, .base = base, .align_mul = alignment, .align_offset = offset);
}

void
pectin_variant_write(nir_builder *b, nir_def *value, nir_def *address, unsigned base,
                     unsigned alignment, unsigned offset, unsigned mask)
{
   nir_store_shared(b, value, address, .base = base, .align_mul = alignment, .align_offset = offset, .write_mask = mask);
}

nir_def *
pectin_variant_coord(nir_builder *b, int x, int y)
{
   return nir_imm_ivec2(b, x, y);
}

nir_def *
pectin_variant_insert(nir_builder *b, nir_tex_instr *tex, unsigned count)
{
   nir_def_init(&tex->instr, &tex->def, count, 32);
   nir_builder_instr_insert(b, &tex->instr);
   return &tex->def;
}
#endif

struct cs_shadow_ref {
   struct shadow_cache_ent *cache_ent;
   struct mf_bo *uncached_bo;
   struct mf_surface dst;
};

struct shadow_request {
   struct mfrp_pass *pass;
   char *err;
   size_t err_size;
};

static const struct pectin_shadow_ops shadow_ops;

static void rp_sampler_state(struct mf_texture_binding *tb, struct pectin_sampler_state state);

struct cs_submission {
   struct mfcs_pipeline *pipeline;
   const struct mfcs_bindings *bindings;
   struct variant_context cache;
   struct variant *variants[8];
   struct mf_compute_dispatch *dispatch;
   struct mf_bo *bos;
   struct cs_shadow_ref *shadows;
   char *err;
   size_t err_size;
};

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
   };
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
      .words = g_scratch->map,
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
   /* Argument samplers associated with each fragment texture slot. */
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
   /* Point draws with [[point_size]] or [[point_coord]] compile the fragment shader
    * with is_points. A value of 2 also flips the point coordinate. */
   uint8_t points;
   uint8_t stencil_step;   /* mfrp_draw_state.stencil_step */
   uint8_t reserved;          /* explicit padding for bytewise comparison */
   uint32_t raster_fragment_mask;
   struct vertex_bindings vertex;
   uint8_t fs_tex[MFCS_MAX_TEXTURES];
   uint32_t fs_swz[MFCS_MAX_TEXTURES];   /* normalized read swizzle, zero for identity */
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
   return pectin_render_arg_resource(&p->vs.info, &p->fs.info, stage, i, out);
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

#include "template_pass.h"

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

static const struct pectin_creation_ops rp_creation_ops;

#ifdef PECTIN_COMPILER_COMPARISON
/* The standalone capture owner borrows the live compiler's tables. Only
 * this adapter reads g_ok and the Mesa blob backing the registry key. */
const struct pectin_creation_ops *
pectin_mfcs_creation(bool *ready)
{
   if (ready)
      *ready = g_ok;
   return &rp_creation_ops;
}

bool
pectin_mfcs_shared(const struct mfrp_pipeline *p)
{
   return p->share_key.b != NULL;
}
#endif

struct mfrp_pipeline *
mfrp_pipeline_create(const struct mfrp_pipeline_desc *d, char *err, size_t err_size)
{
   return pectin_render_create(g_ok, d, err, err_size, &rp_creation_ops);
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

   }
   return progress;
}

#ifndef RP_LARGE_FUNCTION
#define RP_LARGE_FUNCTION 250   /* LLVM instructions */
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
   uint64_t fs_us, t0;
   struct rp_fragment fragment;
   nir_builder attributes;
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

#include "attribute_pass.h"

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

#include "fragment_pass.h"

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

static void
rp_vertex_prepared(void *storage)
{
   struct rp_compile_job *job = storage;
   job->ms = job->p->ms;
   job->ms.points = job->v->key.points;
   job->ms.clip_distances = job->vs->info.clip_distance_array_size;
}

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
   switch (step) {
   case RP_VALIDATE_FS:
      job->fs->info.num_textures = 0;
      job->fs->info.num_images = 0;
      nir_validate_shader(job->fs, "mfrp fs");
      break;
   case RP_CLONE_VS:
      job->vs = rp_clone_template(&p->vs);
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
rp_free_job(struct rp_job *job)
{
   free(job);
}

/* ---- deferred translation ------------------------------------------------ */

static void
rp_discard_templates(struct mfrp_pipeline *p, const char *error)
{
   rp_creation_refused(p, error);
   rp_release_templates(p);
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
   bool ok = false;
   if (p->xlate == RP_X_DONE) {
      const bool vertex = __atomic_load_n(&p->vs.read_only, __ATOMIC_RELAXED);
      const bool fragment = __atomic_load_n(&p->fs.read_only, __ATOMIC_RELAXED);
      ok = pectin_render_can_join(p->qc_fixed_position, vertex, fragment, p->vs.tex_mask, p->fs.tex_mask);
   }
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

/* Whether the variant a draw with 'st' needs is compiled (1), still being or
 * waiting to be compiled (0: its compile is queued now if nobody started it),
 * or failed to compile (-1, the reason in err). A caller that must not wait
 * (WindowServer's frame) asks before mfrp_draw, which would compile it on the
 * spot or wait for it. With no compile thread a queued variant is compiled
 * at its draw: 1. */
int
mfrp_draw_ready(const struct mfrp_draw_state *st, char *err, size_t err_size)
{
   return pectin_pipeline_ready(&rp_variant_lookup, st->pipeline, st, err, err_size);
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
#if defined(PECTIN_ATTRIBUTE_TEST) || defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_OPEN_PASSES_TEST) || defined(PECTIN_PIPELINE_TEST) || \
    defined(PECTIN_DEPTH_STENCIL_TEST) || defined(PECTIN_MIP_CACHE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Lend the actual compiler storage to the offline Rust fixture. */
struct mf_device *
pectin_fixture_device(void)
{
   return &g_dev;
}
#endif

#if defined(PECTIN_PIPELINE_TEST) || defined(PECTIN_VARIANT_TEST)
void
pectin_fixture_validate(nir_shader *shader, const char *label)
{
   nir_validate_shader(shader, label);
}
#endif

#ifdef PECTIN_ATTRIBUTE_TEST
/* Mesa owns these two graphs. Both compile jobs use the real render cursor
 * and attribute operations, with the same source stage and color mask. */
_Static_assert(GLSL_TYPE_UINT == 0 && GLSL_TYPE_INT == 1 && GLSL_TYPE_FLOAT == 2 && GLSL_TYPE_FLOAT16 == 3,
               "attribute value types");
_Static_assert(VARYING_SLOT_VAR0 == 32 && FRAG_RESULT_DATA1 == 5 && FRAG_RESULT_DEPTH == 0,
               "attribute locations");

struct pectin_attribute_pair {
   struct rp_compile_job original, clone;
   struct mfrp_pipeline pipeline;
   struct rp_variant variant;
};

struct pectin_attribute_graphs {
   struct rp_compile_job *original, *clone;
   nir_shader *reference, *lowered;
   const struct pectin_variant_ops *ops;
};
_Static_assert(sizeof(struct pectin_attribute_graphs) == 40 && offsetof(struct pectin_attribute_graphs, ops) == 32,
               "attribute shader ownership");

struct pectin_attribute_pair *
pectin_attribute_create(const char *name, bool fragment)
{
   struct pectin_attribute_pair *pair = calloc(1, sizeof(*pair));
   if (!pair) abort();
   pair->original.attributes = nir_builder_init_simple_shader(fragment ? MESA_SHADER_FRAGMENT : MESA_SHADER_VERTEX,
                                                             mf_nir_options(&g_dev), "%s", name);
   return pair;
}

struct pectin_nir_alu
pectin_attribute_builder(struct pectin_attribute_pair *pair)
{
   return nir_alu_builder(&pair->original.attributes);
}

struct pectin_attribute_graphs
pectin_attribute_clone(struct pectin_attribute_pair *pair, uint32_t mask)
{
   nir_shader *shader = pair->original.attributes.shader;
   nir_shader *clone = nir_shader_clone(NULL, shader);
   if (!clone) abort();
   pair->pipeline.color[0].write_mask = mask;
   pair->original.p = pair->clone.p = &pair->pipeline;
   pair->original.v = pair->clone.v = &pair->variant;
   if (shader->info.stage == MESA_SHADER_FRAGMENT) {
      pair->original.fs = shader;
      pair->clone.fs = clone;
   } else {
      pair->original.vs = shader;
      pair->clone.vs = clone;
   }
   return (struct pectin_attribute_graphs){&pair->original, &pair->clone, shader, clone, &rp_variant_ops};
}

uint64_t
pectin_attribute_outputs(nir_shader *shader, bool *discard)
{
   *discard = shader->info.stage == MESA_SHADER_FRAGMENT && shader->info.fs.uses_discard;
   return shader->info.outputs_written;
}

nir_variable *
pectin_attribute_variable(nir_builder *b, bool output, uint32_t location, uint32_t type, uint32_t channels)
{
   nir_variable *v = nir_variable_create(b->shader, output ? nir_var_shader_out : nir_var_shader_in,
                                         glsl_vector_type(type, channels), output ? "out" : "input");
   v->data.location = location;
   if (output)
      b->shader->info.outputs_written |= BITFIELD64_BIT(location);
   return v;
}

nir_def *pectin_attribute_vertex(nir_builder *b) { return nir_load_vertex_id(b); }
nir_def *pectin_attribute_base(nir_builder *b) { return nir_load_base_vertex(b); }
nir_def *pectin_attribute_load(nir_builder *b, nir_variable *v) { return nir_load_var(b, v); }
nir_def *pectin_attribute_half(nir_builder *b, nir_def *v) { return nir_f2f16(b, v); }
nir_def *pectin_attribute_float(nir_builder *b, nir_def *v) { return nir_f2f32(b, v); }

void
pectin_attribute_store(nir_builder *b, nir_variable *out, nir_def *value, unsigned mask)
{
   nir_store_var(b, out, value, mask);
}

nir_def *
pectin_attribute_vector(nir_builder *b, nir_def **values, unsigned count)
{
   return nir_vec(b, values, count);
}

nir_def *
pectin_attribute_fetch(nir_builder *b, nir_def *target, unsigned component)
{
   return nir_load_tlb_color_brcm(b, 1, 32, target, .base = 0, .component = component);
}
#endif

#ifdef PECTIN_OPEN_PASSES_TEST
struct mf_job_pool *const *
pectin_open_pass_pools(void)
{
   g_ok = true;
   return rp_window_server() ? NULL : g_rp_pools;
}
#endif

#ifdef PECTIN_PIPELINE_TEST
/* Access to private compiler storage and Mesa's inline NIR operations.
 * Keep the same production shader compilation and queue hooks. */
_Static_assert(MFCS_PARAM_UBO == 31 && PARAM_GRID == 0, "grid parameter layout");
_Static_assert(MF_FORMAT_RG11B10F == 22 && MF_FORMAT_RGBA16F == 3, "blend formats");
_Static_assert(sizeof(struct shader_scan) == 32 && offsetof(struct shader_scan, shader) == 0 &&
               offsetof(struct shader_scan, function) == 8 && offsetof(struct shader_scan, block) == 16 &&
               offsetof(struct shader_scan, instruction) == 24, "read-only NIR cursor");
_Static_assert(sizeof(nir_scalar) == 16 && offsetof(nir_scalar, def) == 0 &&
               offsetof(nir_scalar, comp) == 8 && sizeof(((nir_scalar *)0)->comp) == 4, "NIR scalar");

nir_shader *
pectin_fixture_compute_template(const struct mfcs_pipeline *pipeline)
{
   return pipeline->tmpl;
}

nir_shader *
pectin_fixture_clone_vertex(const struct mfrp_pipeline *pipeline)
{
   return rp_clone_template(&pipeline->vs);
}

const uint32_t *
pectin_fixture_grid(void)
{
   return (const uint32_t *)((const uint8_t *)g_scratch->map + PARAM_GRID);
}

/* Return the tags of pipeline_test::nir::Kind in shader order. */
uint8_t
pectin_fixture_next(struct shader_scan *scan, const nir_intrinsic_instr **out)
{
   do {
      nir_instr *instr;
      while ((instr = scan_next_instruction(scan))) {
         if (instr->type != nir_instr_type_intrinsic)
            continue;
         *out = nir_instr_as_intrinsic(instr);
         switch ((*out)->intrinsic) {
         case nir_intrinsic_load_ubo: return 1;
         case nir_intrinsic_store_ssbo: return 2;
         case nir_intrinsic_store_shared: return 3;
         case nir_intrinsic_store_deref: return 4;
         case nir_intrinsic_store_global_2x32: return 5;
         case nir_intrinsic_global_atomic_2x32: return 6;
         case nir_intrinsic_store_output: return 7;
         default: break;
         }
      }
   } while (scan_next_function(scan));
   return 0;
}

bool
pectin_fixture_ubo_index(const nir_intrinsic_instr *in, uint64_t *index)
{
   if (!nir_src_is_const(in->src[0]))
      return false;
   *index = nir_src_as_uint(in->src[0]);
   return true;
}

unsigned
pectin_fixture_components(const nir_intrinsic_instr *in)
{
   return in->src[0].ssa->num_components;
}

nir_scalar
pectin_fixture_resolve(const nir_intrinsic_instr *in, unsigned src, unsigned channel)
{
   return nir_scalar_resolved(in->src[src].ssa, channel);
}

bool
pectin_fixture_u2u16(nir_scalar scalar)
{
   return nir_scalar_is_alu(scalar) && nir_scalar_alu_op(scalar) == nir_op_u2u16;
}

nir_scalar
pectin_fixture_alu_input(nir_scalar scalar)
{
   return nir_scalar_chase_alu_src(scalar, 0);
}

bool
pectin_fixture_load(nir_scalar scalar, uint64_t *index, uint64_t *offset)
{
   if (!nir_scalar_is_intrinsic(scalar) || nir_scalar_intrinsic_op(scalar) != nir_intrinsic_load_ubo)
      return false;
   const nir_intrinsic_instr *load = nir_def_as_intrinsic(scalar.def);
   *index = nir_src_as_uint(load->src[0]);
   *offset = nir_src_as_uint(load->src[1]);
   return true;
}

bool
pectin_fixture_position(const nir_intrinsic_instr *in)
{
   return nir_intrinsic_get_var(in, 0)->data.location == VARYING_SLOT_POS;
}

bool
pectin_fixture_constant(nir_scalar scalar, double *value)
{
   if (!nir_scalar_is_const(scalar))
      return false;
   *value = nir_scalar_as_float(scalar);
   return true;
}

#ifdef PECTIN_COMPILER_COMPARISON
_Static_assert(MF_MAX_JOB_BOS == 64, "argument buffer job limit");
_Static_assert(MF_ATTR_USHORT == 8 && MF_ATTR_UBYTE == 9 && MF_ATTR_UBYTE_SCALED == 10, "vertex formats");
_Static_assert(sizeof(struct rp_compile_job) == 1808 && _Alignof(struct rp_compile_job) == 8,
               "offline variant compilation frame");

const struct pectin_variant_ops *
pectin_fixture_variants(void)
{
   return &rp_variant_ops;
}

#ifdef PECTIN_CONFIG_TEST
_Static_assert(RP_LARGE_FUNCTION == 0, "configuration fixture specializes every size");
_Static_assert(sizeof(struct rp_fragment) == 1064 && _Alignof(struct rp_fragment) == 8 &&
               sizeof(struct blob) == 32 && _Alignof(struct blob) == 8, "offline fragment storage");
_Static_assert(offsetof(struct mfrp_draw_state, fs_config_size) == 9660 &&
               offsetof(struct mfrp_draw_state, fs_config) == 9661 &&
               offsetof(struct mfrp_draw_state, fs_values) == 9725, "draw configuration");
_Static_assert(THREAD_EXTENDED_INFO == 5 && THREAD_EXTENDED_INFO_COUNT == 28 &&
               sizeof(thread_extended_info_data_t) == 112 &&
               offsetof(thread_extended_info_data_t, pth_curpri) == 36, "compiler priority");

bool
pectin_fixture_start(void *(*worker)(void *), void *arg)
{
   pthread_t thread;
   return rp_thread_start(&thread, worker, arg, true);
}

nir_shader **
pectin_fixture_fragment(struct rp_fragment *ctx, const struct mfrp_pipeline *p, const struct rp_key *key,
                        const struct rp_field (**fields)[RP_MAX_FIELDS], uint32_t *count, bool *cacheable)
{
   *ctx = (struct rp_fragment){ .p = p, .key = key };
   *fields = &p->field;
   *count = p->nfields;
   *cacheable = p->cacheable;
   return &ctx->stage.tmpl;
}

void
pectin_fixture_save(struct mfrp_pipeline *p, struct blob *saved, bool hide)
{
   *saved = p->fs.packed;
   if (hide)
      blob_init(&p->fs.packed);
}

void
pectin_fixture_restore(struct mfrp_pipeline *p, const struct blob *saved)
{
   p->fs.packed = *saved;
}

uint64_t
pectin_fixture_buffer_index(const nir_intrinsic_instr *in)
{
   return nir_src_as_uint(in->src[0]);
}
#endif

/* The partial-group interpreter owns its shader clones. These views use
 * Mesa 26.3.2 nir.h inline accessors to borrow control flow, SSA and swizzles.
 * Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom. MIT license. */
_Static_assert(sizeof(nir_const_value) == 8 && _Alignof(nir_const_value) == 8 &&
               NIR_ALU_MAX_INPUTS == 16 && NIR_MAX_VEC_COMPONENTS == 16 && sizeof(nir_op) == 4,
               "partial-group NIR values");

uint32_t
pectin_fixture_versions(const struct mfcs_pipeline *p, uint8_t *bounded)
{
   if (p->variants)
      *bounded = p->variants->key.bounded;
   return p->nvariants;
}

nir_shader *
pectin_group_clone(const nir_shader *s)
{
   nir_shader *k = nir_shader_clone(NULL, s);
   NIR_PASS(_, k, nir_lower_vars_to_ssa);
   NIR_PASS(_, k, nir_opt_constant_folding);
   nir_index_ssa_defs(nir_shader_get_entrypoint(k));
   return k;
}

bool
pectin_group_offset(const nir_intrinsic_instr *in, uint64_t *offset)
{
   if (!nir_src_is_const(in->src[1]))
      return false;
   *offset = nir_src_as_uint(in->src[1]);
   return true;
}

nir_cf_node *
pectin_group_entry(nir_shader *s, uint16_t size[3], uint32_t *defs)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   *defs = impl->ssa_alloc;
   memcpy(size, s->info.workgroup_size, sizeof(s->info.workgroup_size));
   return &nir_start_block(impl)->cf_node;
}

nir_cf_node *
pectin_group_node(nir_cf_node *node, uint32_t *kind, uint32_t *condition, void **first, nir_cf_node **second)
{
   switch (node->type) {
   case nir_cf_node_block:
      *kind = 0;
      *first = nir_block_first_instr(nir_cf_node_as_block(node));
      break;
   case nir_cf_node_if: {
      nir_if *nif = nir_cf_node_as_if(node);
      *kind = 1;
      *condition = nif->condition.ssa->index;
      *first = &nir_if_first_then_block(nif)->cf_node;
      *second = &nir_if_first_else_block(nif)->cf_node;
      break;
   }
   case nir_cf_node_loop:
      *kind = 2;
      *first = &nir_loop_first_block(nir_cf_node_as_loop(node))->cf_node;
      break;
   default: abort();
   }
   return nir_cf_node_next(node);
}

struct pectin_group_instruction {
   const void *data;
   uint32_t kind, dst, count, argument, src[3], detail;
};
_Static_assert(sizeof(struct pectin_group_instruction) == 40 &&
               offsetof(struct pectin_group_instruction, kind) == 8 &&
               offsetof(struct pectin_group_instruction, src) == 24 &&
               offsetof(struct pectin_group_instruction, detail) == 36, "NIR instruction view");

nir_instr *
pectin_group_instr(nir_instr *instr, struct pectin_group_instruction *view)
{
   *view = (struct pectin_group_instruction){0};
   switch (instr->type) {
   case nir_instr_type_undef: case nir_instr_type_deref: break;
   case nir_instr_type_phi: {
      const nir_phi_instr *phi = nir_instr_as_phi(instr);
      view->kind = 1;
      view->data = phi;
      view->dst = phi->def.index;
      break;
   }
   case nir_instr_type_load_const: {
      const nir_load_const_instr *k = nir_instr_as_load_const(instr);
      view->kind = 2;
      view->data = k->value;
      view->dst = k->def.index;
      view->count = k->def.num_components;
      break;
   }
   case nir_instr_type_alu: {
      const nir_alu_instr *alu = nir_instr_as_alu(instr);
      const nir_op_info *info = &nir_op_infos[alu->op];
      view->kind = 3;
      view->data = alu;
      view->dst = alu->def.index;
      view->count = alu->def.num_components;
      view->argument = alu->op;
      view->src[0] = info->num_inputs;
      view->src[1] = alu->def.bit_size;
      view->detail = info->output_size || nir_alu_type_get_type_size(info->output_type);
      break;
   }
   case nir_instr_type_jump: {
      const nir_jump_instr *jump = nir_instr_as_jump(instr);
      view->kind = 4;
      view->argument = jump->type == nir_jump_break ? 1 : jump->type == nir_jump_continue ? 2 : 0;
      break;
   }
   case nir_instr_type_intrinsic: {
      const nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
      const nir_intrinsic_info *info = &nir_intrinsic_infos[in->intrinsic];
      view->kind = 5;
      view->data = info->name;
      if (info->has_dest) {
         view->dst = in->def.index;
         view->count = in->def.num_components;
      }
      for (unsigned i = 0; i < MIN2(info->num_srcs, 3); ++i)
         view->src[i] = in->src[i].ssa->index;
      if (in->intrinsic == nir_intrinsic_store_ssbo)
         view->count = in->src[0].ssa->num_components;
      if (nir_intrinsic_has_base(in))
         view->argument = nir_intrinsic_base(in);
      if (in->intrinsic == nir_intrinsic_shared_atomic)
         view->detail = nir_intrinsic_atomic_op(in) == nir_atomic_op_iadd;
      if (in->intrinsic == nir_intrinsic_barrier)
         view->detail = nir_intrinsic_execution_scope(in) >= SCOPE_WORKGROUP;
      break;
   }
   default:
      view->kind = 6;
      view->argument = instr->type;
   }
   return nir_instr_next(instr);
}

uint32_t
pectin_group_phi(nir_phi_instr *phi, nir_cf_node *from)
{
   return nir_phi_get_src_from_block(phi, nir_cf_node_as_block(from))->src.ssa->index;
}

uint32_t
pectin_group_input(const nir_alu_instr *alu, unsigned i, uint32_t *count, uint32_t *bits, uint8_t swizzle[16])
{
   const nir_def *src = alu->src[i].src.ssa;
   *count = nir_ssa_alu_instr_src_components(alu, i);
   *bits = nir_alu_type_get_type_size(nir_op_infos[alu->op].input_types[i]) ? 0 : src->bit_size;
   memcpy(swizzle, alu->src[i].swizzle, *count);
   return src->index;
}

struct pectin_fixture_vertex {
   const char *name;
   uint32_t attributes, targets;
   uint8_t type[2], components[2], write_mask, blend;
   bool read_only;
};

struct pectin_fixture_program {
   const struct mf_render_pipeline *pipeline;
   uint32_t instructions;
   bool msaa, fragment, writes_z, writes_z_from_fep, disable_ez;
};

_Static_assert(sizeof(struct pectin_fixture_vertex) == 24 &&
               offsetof(struct pectin_fixture_vertex, attributes) == 8 &&
               offsetof(struct pectin_fixture_vertex, type) == 16 &&
               offsetof(struct pectin_fixture_vertex, read_only) == 22, "vertex observations");
_Static_assert(sizeof(struct pectin_fixture_program) == 24 &&
               offsetof(struct pectin_fixture_program, instructions) == 8 &&
               offsetof(struct pectin_fixture_program, msaa) == 12 &&
               offsetof(struct pectin_fixture_program, disable_ez) == 16, "program observations");

struct pectin_fixture_vertex
pectin_fixture_vertex(const struct mfrp_pipeline *p)
{
   return (struct pectin_fixture_vertex){
      p->name, p->nattrs, p->fs.info.render_target_mask, { p->attr_type[0], p->attr_type[1] },
      { p->attr_comps[0], p->attr_comps[1] }, p->color[0].write_mask, p->color[0].blend, p->fs.read_only,
   };
}

struct pectin_fixture_program
pectin_fixture_program(const struct rp_variant *v)
{
   const struct v3d_fs_prog_data *fs = (const void *)v->rp.fs.prog_data;
   return (struct pectin_fixture_program){
      &v->rp, v->rp.fs.qpu_count, v->rp.msaa, fs != NULL,
      fs && fs->writes_z, fs && fs->writes_z_from_fep, fs && fs->disable_ez,
   };
}

uint8_t
pectin_fixture_clip_slot(unsigned distance, unsigned component)
{
   return v3d_slot_from_slot_and_component(VARYING_SLOT_CLIP_DIST0 + distance, component).slot_and_component;
}

#ifdef PECTIN_SPLIT_PASS_TEST
uint32_t
pectin_split_job_count(const struct mfrp_pass *ps, uint32_t *depth_stride)
{
   if (depth_stride)
      *depth_stride = ps->zs[0].layer_stride;
   return ps->njobs;
}
#endif

struct mf_job *
pectin_fixture_job(struct mfrp_pass *ps, struct mf_bo **counter)
{
   *counter = ps->vis_bo[0];
   return &ps->job;
}

/* Synchronous stages are published before inspection. Deferred translation
 * exposes only the synchronization objects and state protected by the lock. */
void
pectin_fixture_stages(const struct mfrp_pipeline *p, const struct mf_air_info **vs,
                      const struct mf_air_info **fs, uint32_t *textures, uint32_t *samplers)
{
   *vs = &p->vs.info;
   *fs = &p->fs.info;
   *textures = p->fs.tex_mask;
   *samplers = p->fs.smp_mask;
}

void
pectin_fixture_translation(struct mfrp_pipeline *p, pthread_mutex_t **lock, pthread_cond_t **cond,
                           const int **state, const char **error)
{
   *lock = &p->lock;
   *cond = &p->cond;
   *state = &p->xlate;
   *error = p->xlate_err;
}
#endif
#endif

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
               offsetof(struct mfcs_perf_frame, shadow_tfu_us) == 88 && offsetof(struct mfcs_perf_frame, shadow_hits) == 96 &&
               offsetof(struct mfcs_perf_frame, shadow_misses) == 100 && offsetof(struct mfcs_perf_frame, mfrp_us) == 104 &&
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

static const struct perf_io frame_io = {perf_enabled, perf_open, close, perf_write, perf_sample, perf_caller_offset};
#define MFCS_FRAME_IO (&frame_io)
#else
#define MFCS_FRAME_IO NULL
#endif

#ifdef PECTIN_COMPILER_COMPARISON
/* The standalone workload reads the same counters directly in Rust. */
const struct perf_io *const pectin_mfcs_frame_io = MFCS_FRAME_IO;
#endif

void
mfcs_perf_take(struct mfcs_perf_frame *out)
{
   pectin_perf_take(out, MFCS_FRAME_IO);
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

static struct pectin_pass_shadows
rp_pass_shadows(void *data)
{
   struct mfrp_pass *ps = data;
   return (struct pectin_pass_shadows){ps->shadow, &ps->nshadow, &ps->nshadow_copied};
}

static const struct pectin_pass_storage rp_storage_ops = {
   .cache = &rp_cache_ops, .start = rp_release_start, .shadows = rp_pass_shadows,
   .pools = g_rp_pools, .busy = g_rp_pool_busy,
};

#if defined(PECTIN_PIPELINE_TEST) && defined(PECTIN_COMPILER_COMPARISON)
const struct pectin_pass_storage *
pectin_fixture_storage(pthread_mutex_t **lock)
{
   *lock = &g_lock;
   return &rp_storage_ops;
}
#endif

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

#ifdef PECTIN_DEPTH_STENCIL_TEST
_Static_assert(sizeof(struct rp_completion) == 632 && _Alignof(struct rp_completion) == 8,
               "render split frame");
_Static_assert(MF_FORMAT_D16 == 7 && MF_TILING_UIF_NO_XOR == 1 && MFCS_TEX_2D_ARRAY == 3,
               "depth and stencil formats");

FILE *
pectin_depth_ready(void)
{
   g_ok = true;
   return stderr;
}

const struct mf_zs_target *
pectin_depth_state(const struct mfrp_pass *ps, struct mf_bo **scratch, const uint8_t **list,
                   uint32_t *capacity, uint32_t *format)
{
   *scratch = ps->zs_scratch[1];
   *list = ps->job.indirect.base;
   *capacity = ps->job.indirect.size;
   *format = ps->zs_fmt;
   return ps->job.zs;
}

const struct pectin_completion_ops *
pectin_depth_split(struct rp_completion *job, struct mfrp_pass *ps, char *err, size_t size, bool *prepare)
{
   *job = (struct rp_completion){.pass = ps, .reason = MF_RP_BARRIER, .err = err, .err_size = size};
   *prepare = ps->prepare_split != NULL;
   return &rp_completion_ops;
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
      .render = ps->shadow, .count = &ps->nshadow,
      .error = job->err, .capacity = job->err_size,
   };
}

static const struct pectin_shadow_ops shadow_ops = {
   .wrappers = shadow_wrappers, .cache = &rp_cache_ops, .queue = &rp_queue,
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
rp_release_draw_tables(void *data)
{
   struct rp_draw_context *ctx = data;
   free(ctx->ubos);
   free(ctx->used);
   free(ctx->offs);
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

   case RP_DRAW_CLIP:
      ps->qc[arg].clip = (struct mf_rect){d->sc_x0, d->sc_y0, d->sc_x1, d->sc_y1};
      return true;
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
   struct rp_completion job = {.pass = ps, .reason = MF_RP_BARRIER, .err = err, .err_size = err_size};
   return pectin_complete_barrier(ps, &job, &rp_completion_ops, rp_lock_barrier, compiler_unlock, err, err_size);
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
   return pectin_set_color_store(ps ? ps->rts : NULL, ps ? ps->resolve_surf : NULL, ps ? ps->nrt : 0,
                                 index, store, resolve, ps, rp_lock_colors, compiler_unlock, err, err_size);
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

static struct pectin_depth
rp_depth_state(void *data)
{
   const struct rp_completion *job = data;
   const struct mfrp_pass *ps = job->pass;
   return (struct pectin_depth){ps->job.zs, ps->zs_scratch};
}

static void
rp_prepare_mirrors(struct mfrp_pass *ps)
{
   ps->prepare_split(ps->prepare_ctx);
}

static const struct pectin_completion_ops rp_completion_ops = {
   .last_us = rp_last_job_us, .last_status = rp_last_kr, .log = logf_,
   .prepare = rp_prepare_mirrors, .copies = { .status = rp_copy_status, .reader = rp_copy_reader },
   .submit = rp_in_flight,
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
   pthread_mutex_unlock(&g_lock);
   return ok;
}

#ifdef PECTIN_DEPTH_STENCIL_TEST
/* Decode the independent Mesa 7.1 specification after the encoder finishes.
 * Keep generated packet names out of the rest of this translation unit. */
#define __gen_user_data void
#define __gen_address_type uint32_t
#define __gen_address_offset(reloc) (*(reloc))
#define __gen_emit_reloc(cl, reloc)
#define __gen_unpack_address(cl, s, e) (__gen_unpack_uint(cl, s, e) << (31 - (e - s)))
#include "broadcom/common/v3d_macros.h"
#include "broadcom/cle/v3dx_pack.h"

_Static_assert(V3D71_TILE_COORDINATES_IMPLICIT_opcode == 125 && V3D71_TILE_COORDINATES_IMPLICIT_length == 1 &&
               V3D71_END_OF_LOADS_opcode == 26 && V3D71_END_OF_LOADS_length == 1 &&
               V3D71_END_OF_TILE_MARKER_opcode == 27 && V3D71_CLEAR_RENDER_TARGETS_opcode == 25 &&
               V3D71_LOAD_TILE_BUFFER_GENERAL_opcode == 30 && V3D71_LOAD_TILE_BUFFER_GENERAL_length == 13 &&
               V3D71_STORE_TILE_BUFFER_GENERAL_opcode == 29 && V3D71_STORE_TILE_BUFFER_GENERAL_length == 13,
               "V3D 7.1 tile list opcodes and sizes");
_Static_assert(Z == 9 && STENCIL == 10 && V3D_OUTPUT_IMAGE_FORMAT_D32F == 40 &&
               V3D_OUTPUT_IMAGE_FORMAT_D16 == 42 && V3D_OUTPUT_IMAGE_FORMAT_S8 == 44 &&
               V3D_MEMORY_FORMAT_RASTER == 0 && V3D_MEMORY_FORMAT_UIF_NO_XOR == 4 &&
               V3D_MEMORY_FORMAT_UIF_XOR == 5 && V3D_DECIMATE_MODE_SAMPLE_0 == 0 &&
               V3D_DECIMATE_MODE_ALL_SAMPLES == 3, "V3D 7.1 depth and stencil fields");

struct pectin_depth_transfer {
   uint32_t buffer, format, address, memory, stride, decimate;
};
_Static_assert(sizeof(struct pectin_depth_transfer) == 24, "unpacked depth transfer");

struct pectin_depth_transfer
pectin_depth_unpack(const uint8_t *bytes, bool store)
{
   if (store) {
      struct V3D71_STORE_TILE_BUFFER_GENERAL op;
      V3D71_STORE_TILE_BUFFER_GENERAL_unpack(bytes, &op);
      return (struct pectin_depth_transfer){op.buffer_to_store, op.output_image_format, op.address,
                                            op.memory_format, op.height_in_ub_or_stride, op.decimate_mode};
   }
   struct V3D71_LOAD_TILE_BUFFER_GENERAL op;
   V3D71_LOAD_TILE_BUFFER_GENERAL_unpack(bytes, &op);
   return (struct pectin_depth_transfer){op.buffer_to_load, op.input_image_format, op.address,
                                         op.memory_format, op.height_in_ub_or_stride, op.decimate_mode};
}
#endif

#if defined(PECTIN_MIP_CACHE_TEST) || defined(PECTIN_SHARED_JOBS_TEST)
_Static_assert(sizeof(struct mfrp_ticket) == 12 && offsetof(struct mfrp_ticket, failed) == 4 &&
               offsetof(struct mfrp_ticket, fault) == 8, "render ticket");
_Static_assert(sizeof(struct rp_completion) == 632 && _Alignof(struct rp_completion) == 8, "render completion");

const struct pectin_completion_ops *
pectin_fixture_completion(struct rp_completion *job, struct mfrp_pass *ps, char *err, size_t size)
{
   *job = (struct rp_completion){.pass = ps, .err = err, .err_size = size};
   return &rp_completion_ops;
}
#endif

#ifdef PECTIN_SHARED_JOBS_TEST
struct pectin_shared_fields {
   struct pectin_pass_shadows shadows;
   bool *writes_memory;
   const uint64_t *receipt;
};
_Static_assert(sizeof(struct pectin_shared_fields) == 40 && offsetof(struct pectin_shared_fields, receipt) == 32,
               "shared pass fields");

struct pectin_shared_fields
pectin_shared_fields(struct mfrp_pass *ps)
{
   return (struct pectin_shared_fields){rp_pass_shadows(ps), &ps->writes_memory, &ps->receipt};
}

uint32_t
pectin_shared_count(void)
{
   return rp_pending_count();
}
#endif

#ifdef PECTIN_MIP_CACHE_TEST
/* Lend the compiler's private storage to the single-threaded offline fixture. */
struct pectin_mip_globals {
   struct mf_iokit *client, **used;
   bool *queued;
   unsigned *pending;
   struct mfrp_pass **waiting;
   _Atomic unsigned *count;
   const struct pectin_pending_ops *ops;
   const struct pectin_shadow_ops *shadow;
};
struct pectin_mip_pass {
   struct mfrp_pass *pass;
   struct pectin_wrappers wrappers;
   struct mf_job *job;
   struct rp_qc_bounds *draws;
   uint64_t *receipt;
   bool *post;
};
struct pectin_mip_pipeline {
   struct mfrp_pipeline *pipeline;
   bool *fixed, *vertex_read, *fragment_read;
   uint32_t *vertex_mask, *fragment_mask;
   int *translation;
};
_Static_assert(sizeof(struct pectin_mip_globals) == 64 && sizeof(struct pectin_mip_pass) == 56 &&
               sizeof(struct pectin_mip_pipeline) == 56, "mip fixture views");
_Static_assert(sizeof(struct shadow_request) == 24 && offsetof(struct shadow_request, err) == 8 &&
               offsetof(struct shadow_request, err_size) == 16, "locked mip requests");

struct pectin_mip_globals
pectin_mip_ready(void)
{
   g_ok = true;
   return (struct pectin_mip_globals){&g_kio, &g_kio_used, &g_kio.queued_compute, &g_kio.render_pending,
                                      in_flight, &in_flight_count, &rp_pending_ops, &shadow_ops};
}

bool
pectin_mip_allocate(struct pectin_mip_pass *out)
{
   struct mfrp_pass *ps = calloc(1, sizeof(*ps));
   if (!ps) return false;
   *out = (struct pectin_mip_pass){ps, rp_wrappers(ps), &ps->job, ps->qc, &ps->receipt, &ps->post_sync};
   return true;
}

void
pectin_mip_shape(struct mfrp_pass *ps, uint32_t width, uint32_t height)
{
   ps->width = width;
   ps->height = height;
   ps->nrt = ps->samples = ps->layers = ps->njobs = 1;
}

void
pectin_mip_target(struct mfrp_pass *ps, struct mf_surface surface, struct mf_rect bounds)
{
   ps->rts[0] = (struct mf_rt_target){.surf = surface, .load = MF_LOAD_LOAD, .store = true};
   ps->job.rt[0] = ps->rts[0];
   ps->job.store_bounds = bounds;
}

struct pectin_cache_mip
pectin_mip_store(const struct mf_surface *surface, const struct mfcs_texture *texture, uint64_t generation)
{
   return shadow_cache_mip(surface, texture, generation);
}

struct pectin_mip_pipeline
pectin_mip_pipeline(void)
{
   struct mfrp_pipeline *p = calloc(1, sizeof(*p));
   if (!p) return (struct pectin_mip_pipeline){0};
   pthread_mutex_init(&p->lock, NULL);
   return (struct pectin_mip_pipeline){p, &p->qc_fixed_position, &p->vs.read_only, &p->fs.read_only,
                                       &p->vs.tex_mask, &p->fs.tex_mask, &p->xlate};
}

void
pectin_mip_release_pipeline(struct mfrp_pipeline *p)
{
   pthread_mutex_destroy(&p->lock);
   free(p);
}

const void *
pectin_mip_unmapped(void *context, uint32_t handle, uint32_t va, size_t *size)
{
   return NULL;
}
#endif
