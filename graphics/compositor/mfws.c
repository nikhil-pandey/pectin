/* mfws.c - see mfws.h. */
#include "mfws.h"
#include "batch.h"
#include "picture.h"
#include "rings.h"
#include "upload.h"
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
#define PARAM_STRIDE 1024u
#define UPLOAD_SM_SIZE (1u << 20)   /* whole small draws or individual small inputs */
#define UPLOAD_LG_SIZE (10u << 20)  /* staging ring for large CPU-only textures (<= 10 MiB) */
#define BIG_CACHE_MAX (64u << 20)   /* persistent cached BO for >10 MiB CPU textures (4K wallpaper / SAT) */
#define MAX_UPLOADS 32
#define VERTEX_STRIDE 40u           /* pos2 + uv4 + colour4 floats */
#define MAX_PARTS 12                /* recorded passes per batch (mfws_call) */
#define MAX_FOREIGN 40              /* textures + target per batch (job limit is 64 BOs) */
#define MAX_PIPES 1024
#define NSUB 24                     /* submission slots: jobs the GPU may be behind before the CPU waits.
                                     * With the passes of mfcs.c they fit the kernel's job queue. */
#define NLARGE 8                    /* large upload buffers, shared by the slots */

/* ---- state ------------------------------------------------------------------ */

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static int g_env = -1;              /* PECTIN_WS_GPU */
static bool g_inited, g_dead;
/* The kernel resets the GPU after a failed job and goes on, so one failure costs one job. Several in a row turn the
 * GPU path off for a while, longer each time, until jobs work again.
 * Unlike Apple: the CPU draws meanwhile. Apple's window server only redraws the screen after a failed job. */
#define FAILURES_IN_A_ROW 4
#define FAILURE_MEMORY_NS 10000000000ull   /* working this long forgets the failures before */
#define PAUSE_MIN_NS 1000000000ull
#define PAUSE_MAX_NS 60000000000ull
static uint64_t g_failed_ns, g_pause_ns = PAUSE_MIN_NS, g_resume_ns;   /* g_resume_ns: end of the pause, 0 = not paused */
static unsigned g_failures;
static FILE *g_log;
static struct mf_iokit g_kio;
static struct mf_device g_dev;

struct pipe_slot {
   bool tried, ok;
   uint64_t key;
   struct mf_render_pipeline p;
};
static struct pipe_slot g_pipes[MAX_PIPES];

struct upload_ent {
   uint32_t second_width, second_rows;
   const void *cpu;
   const void *alpha_cpu;
   uint32_t width, height, src_pitch, alpha_src_pitch;
   int fmt;
   struct mf_bo *bo;
   uint32_t off, dst_pitch, alpha_off, alpha_dst_pitch;
};

struct batch {
   bool active;
   struct mfws_surface dst;
   struct mf_bo dst_bo;
   struct mf_surface surf;
   struct mf_bo twin_bo;                /* onepass: the BGRA copy of dst, RT1 or a second store of RT0 */
   struct mf_job job;
   struct mf_bo foreign[MAX_FOREIGN];
   uint64_t foreign_gen[MAX_FOREIGN];   /* synctrack: content generation sampled (0 = unknown/mixed) */
   uint32_t nforeign;
   uint32_t vb_used, param_used;
   uint32_t upload_sm_used, upload_lg_used;
   struct upload_ent uploads[MAX_UPLOADS];
   uint32_t nuploads;
   uint32_t draws;
   uint32_t ops;   /* perf: bit MFWS_OP_* of each kind of draw in the batch */
   char blur[80];  /* perf: the batch's first MFWS_OP_BLUR draw (taps, sym, source, area, reach) */
   uint64_t *receipts[MAX_PARTS];       /* mfws_call: who waits for the batch's queue number */
   uint32_t nparts;
   /* same picture: a hash of everything drawn (0: something is not covered), and the target's content generation
    * before the batch and after its last draw */
   uint64_t hash, gen_before, gen_after;
};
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
   struct mf_bo *compact, *vb, *params, *upload_sm, *upload_lg;
   bool upload_sm_tried;
   bool pending;
   uint64_t seqno;
   bool need_post_sync;
   struct mf_bo dst_bo;
   bool used_big_cache;
   uint32_t draws, w, h, ops, ntex;
   uint64_t submit_ns;   /* perf: when SUBMIT_CL2 returned */
   uint32_t tex_kb;      /* perf: size of the BOs the job samples (KiB) */
   uint32_t upl_kb;      /* perf: texels the CPU copied into upload buffers for it (KiB) */
   uint32_t sync_kb;     /* perf: CPU-mapped BOs it cache-syncs (KiB); by userspace or the kernel */
   bool user_sync;
};
static struct sub_slot g_slots[NSUB];
static int g_cur_slot, g_next_slot, g_last_slot;   /* of g_batch or the next batch, of the one after it, last submitted */
static int g_parked_slot = -1;
static struct { struct mf_bo *bo; int slot; } g_large[NLARGE];   /* and the slot that used it last */
static uint32_t g_large_next;

// Cache maintenance operates on whole buffer objects. Pack the beginning
// of each stream into one page owned by the submission slot. Later records
// keep their logical offsets in the full-size buffers, so previously encoded
// commands keep pointing at immutable data until the slot retires.
enum {
   COMPACT_BYTES = 16 * 1024,
   DRAW_MAX_BUFFERS = 7, // three shader programs, two sources, vertices and parameters
};

/* These allocation sizes are also used by rings.rs. */
_Static_assert(COMPACT_BYTES == 16384 && VB_SIZE == 524288 && PARAM_SIZE == 151552 && PARAM_STRIDE == 1024 &&
               UPLOAD_SM_SIZE == 1048576 && UPLOAD_LG_SIZE == 10485760 && BIG_CACHE_MAX == 67108864 &&
               MAX_FOREIGN == 40, "draw ring capacities");

static struct pectin_usage
ring_usage(void)
{
   return (struct pectin_usage){g_batch.vb_used, g_batch.param_used, g_batch.upload_sm_used, g_batch.upload_lg_used};
}

struct draw_streams {
   struct mf_bo *vertex, *params;
   uint32_t param_offset;
};

static struct draw_streams
draw_streams(uint32_t vertex_bytes, uint32_t param_bytes)
{
   const struct sub_slot *slot = &g_slots[g_cur_slot];
   const struct pectin_streams plan = pectin_draw_streams(ring_usage(), vertex_bytes, param_bytes);
   return (struct draw_streams){
      .vertex = plan.vertex_compact ? slot->compact : slot->vb,
      .params = plan.params_compact ? slot->compact : slot->params,
      .param_offset = plan.param_offset,
   };
}

// Switching from a shared page to dedicated storage can add up to two
// handles. Count those only near the submission limit.
static bool
draw_fits(uint32_t vertex_bytes, uint32_t param_bytes)
{
   const struct mf_job *job = &g_batch.job;
   if (job->bo_count + DRAW_MAX_BUFFERS <= MF_MAX_JOB_BOS) return true;
   const struct draw_streams streams = draw_streams(vertex_bytes, param_bytes);
   bool vertex = true, params = streams.params != streams.vertex;
   for (unsigned i = 0; i < job->bo_count; ++i) {
      if (job->bos[i] == streams.vertex) vertex = false;
      if (job->bos[i] == streams.params) params = false;
   }
   return job->bo_count + 5 + vertex + params <= MF_MAX_JOB_BOS;
}

static struct {
   struct mf_bo *bo;
   uint32_t cap;
   struct upload_ent snapshot;
   bool used_in_batch;
} g_big_cache;

static uint32_t g_decline_logged;

static struct {
   uint64_t draws, declined, batches, failures, tris;
   uint64_t submit_us, sub_us, wait_us, fused_encs, hw_clears;
} g_stats;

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

int
mfws_enabled(void)
{
   if (g_env < 0) {
      const char *e = getenv("PECTIN_WS_GPU");
      g_env = (e && e[0] == '0') ? 0 : 1;
   }
   if (!g_env)
      return 0;
   const uint64_t resume = __atomic_load_n(&g_resume_ns, __ATOMIC_ACQUIRE);
   if (resume && mf_perf_now_ns() >= resume) {
      pthread_mutex_lock(&g_lock);
      if (g_resume_ns && mf_perf_now_ns() >= g_resume_ns) {
         g_failed_ns = g_resume_ns;
         __atomic_store_n(&g_resume_ns, 0, __ATOMIC_RELEASE);
         g_dead = false;
         logf_("mfws: GPU path on again");
      }
      pthread_mutex_unlock(&g_lock);
   }
   return !g_dead;
}

static bool
init_slots(void)
{
   for (int i = 0; i < NSUB; i++) {
      g_slots[i].compact = mf_bo_create(&g_dev, COMPACT_BYTES, "draw_streams");
      g_slots[i].vb = mf_bo_create(&g_dev, VB_SIZE, "mfws_vb");
      g_slots[i].params = mf_bo_create(&g_dev, PARAM_SIZE, "mfws_params");
      if (!g_slots[i].compact || !g_slots[i].vb || !g_slots[i].params)
         return false;
   }
   g_cur_slot = 0;
   g_next_slot = 1;
   return true;
}

static bool
init_locked(uint32_t conn)
{
   if (g_inited)
      return !g_dead;
   g_inited = true;
   g_log = fopen("/private/tmp/mfws.log", "a");
   logf_("mfws: init (conn 0x%x)", conn);
   if (!mf_iokit_attach(&g_kio, conn, g_log) || !mf_device_init(&g_dev, &mf_iokit_ops, &g_kio)) {
      logf_("mfws: device init failed - GPU path off");
      g_dead = true;
      return false;
   }
   logf_("mfws: disk cache %s", mf_device_use_user_cache(&g_dev) ? "enabled" : "unavailable");
   if (!init_slots()) {
      logf_("mfws: BO allocation failed - GPU path off");
      g_dead = true;
      return false;
   }
   logf_("mfws: ready, V3D %u.%u, %u QPUs, uAPI %s", g_kio.info.ver / 10, g_kio.info.ver % 10,
         g_kio.info.total_qpus, g_kio.has_v2 ? "v2-async" : "v1-sync");
   return true;
}

/* Tests: use any libmfv3d backend instead of attaching to a connection. */
int mfws_init_backend(const struct mf_backend_ops *ops, void *backend, const char *log_path, const char *cache_dir);
int
mfws_init_backend(const struct mf_backend_ops *ops, void *backend, const char *log_path, const char *cache_dir)
{
   pthread_mutex_lock(&g_lock);
   g_inited = true;
   g_env = 1;
   g_log = log_path ? fopen(log_path, "w") : NULL;
   bool ok = mf_device_init(&g_dev, ops, backend);
   if (ok && cache_dir)
      ok = mf_device_set_shader_cache_dir(&g_dev, cache_dir);
   if (ok)
      ok = init_slots();
   g_dead = !ok;
   pthread_mutex_unlock(&g_lock);
   return ok;
}

/* Runtime switches: whole words in /private/tmp/pectin_off (the file the plug-in's own switches
 * use), read again at most every half second. Each word turns one optimization off:
 *   tilecover  a pass that loads its target loads and stores its draws' whole bounding box again
 *   videofilter  a film's texels each read their own luma and chroma again
 *   onepass    the display's BGRA copy is made by a second job again
 *   tilecopy   that second job draws the copy with a shader again
 *   clearfold  a clear-only job is submitted on its own again instead of becoming the next pass's clear
 *   synctrack  a CPU-written texture is cache-synced for every job that samples it again */
static bool
mfws_off(const char *word)
{
   if (!PECTIN_GRAPHICS_DIAGNOSTICS) return false;
   static char s_buf[256];
   static uint64_t s_next;
   const uint64_t now = mf_perf_now_ns();
   if (now >= s_next) {
      s_next = now + 500000000ull;
      char b[256];
      memset(b, 0, sizeof(b));
      FILE *f = fopen("/private/tmp/pectin_off", "r");
      if (f) {
         size_t n = fread(b, 1, sizeof(b) - 1, f);
         b[n] = 0;
         fclose(f);
      }
      memcpy(s_buf, b, sizeof(s_buf));
   }
   const size_t wl = strlen(word);
   for (const char *q = s_buf; (q = strstr(q, word)) != NULL; q += wl) {
      const bool lb = q == s_buf || q[-1] == ' ' || q[-1] == ',' || q[-1] == '\n' || q[-1] == '\t';
      const char e = q[wl];
      if (lb && (e == 0 || e == ' ' || e == ',' || e == '\n' || e == '\t' || e == '\r'))
         return true;
   }
   return false;
}

static void
parts_submitted(struct batch *b, uint64_t receipt)
{
   for (uint32_t i = 0; i < b->nparts; i++)
      __atomic_store_n(b->receipts[i], receipt, __ATOMIC_RELEASE);
   b->nparts = 0;
}

static void drop_held_clear(void);

static void
go_dead(const char *why)
{
   memset(g_drawn, 0, sizeof(g_drawn));   /* a lost job has not drawn its picture */
   /* The owners free the memory of their parts now, so the batch cannot run any more. */
   if (g_batch.nparts) {
      parts_submitted(&g_batch, MF_PART_FAILED);
      g_batch.active = false;
   }
   if (g_parked.nparts) {
      parts_submitted(&g_parked, MF_PART_FAILED);
      g_parked.active = false;
      g_parked_slot = -1;
   }
   g_stats.failures++;
   const uint64_t now = mf_perf_now_ns();
   if (now - g_failed_ns > FAILURE_MEMORY_NS) {
      g_failures = 0;
      g_pause_ns = PAUSE_MIN_NS;
   }
   g_failed_ns = now;
   if (++g_failures < FAILURES_IN_A_ROW) {
      logf_("mfws: %s (failure #%llu, continuing after GPU reset)", why,
            (unsigned long long)g_stats.failures);
      return;
   }
   /* The first failure after the pause starts the next one. */
   g_failures = FAILURES_IN_A_ROW - 1;
   drop_held_clear();
   g_dead = true;
   __atomic_store_n(&g_resume_ns, now + g_pause_ns, __ATOMIC_RELEASE);
   logf_("mfws: %s (failure #%llu) - GPU path off for %llu s", why, (unsigned long long)g_stats.failures,
         (unsigned long long)(g_pause_ns / 1000000000ull));
   g_pause_ns = MIN2(g_pause_ns * 2, PAUSE_MAX_NS);
}

/* ---- shaders ---------------------------------------------------------------- */

/* VS: attr0 = NDC xy, attr1 = (u0 v0 u1 v1), attr2 = colour. */
static nir_shader *
build_vs(void)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_VERTEX, mf_nir_options(&g_dev), "mfws_vs");
   nir_variable *ip = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec_type(2), "pos");
   ip->data.location = VERT_ATTRIB_GENERIC0;
   nir_variable *iu = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec4_type(), "uv");
   iu->data.location = VERT_ATTRIB_GENERIC1;
   nir_variable *ic = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec4_type(), "col");
   ic->data.location = VERT_ATTRIB_GENERIC2;
   nir_variable *op = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "position");
   op->data.location = VARYING_SLOT_POS;
   nir_variable *ou = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "v_uv");
   ou->data.location = VARYING_SLOT_VAR0;
   nir_variable *oc = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "v_col");
   oc->data.location = VARYING_SLOT_VAR1;
   nir_def *p = nir_load_var(&b, ip);
   nir_store_var(&b, op, nir_vec4(&b, nir_channel(&b, p, 0), nir_channel(&b, p, 1), nir_imm_float(&b, 0.0f),
                                  nir_imm_float(&b, 1.0f)), 0xf);
   nir_store_var(&b, ou, nir_load_var(&b, iu), 0xf);
   nir_store_var(&b, oc, nir_load_var(&b, ic), 0xf);
   return b.shader;
}

static nir_def *
ubo_load(nir_builder *b, unsigned ncomp, unsigned index, nir_def *off)
{
   return nir_load_ubo(b, ncomp, 32, nir_imm_int(b, (int)index), off, .align_mul = 4, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

/* Per-draw parameter block (UBO 1, PARAM_STRIDE bytes per draw).
 * Texture t's memory is UBO 2+t. */
struct tex_params {
   float sx, sy, fw, fh;
   int32_t w, h, pitch;
   int32_t last2;             /* 2-plane Y'CbCr: the row offset of the last two words that hold luma */
};
/* The next smaller mip level of a texture. */
struct level_params {
   int32_t w, h, pitch, offset; /* offset: bytes after the level that tex_params describes */
};
struct draw_params {
   struct tex_params tex[2];
   int32_t blend[8];          /* Metal src rgb, dst rgb, op rgb, src a, dst a, op a, write mask (R8 G4 B2 A1) */
   float vcm[20], vcm_p[2];   /* op BVC / VCM */
   int32_t vcm_ok, pad0;
   float bvcm[20], bvcm_p[2]; /* blend VCM */
   int32_t bvcm_ok, pad1;
   float tf[12];              /* texture function */
   float st[2][12];           /* MFWS_IN_RRG / RSD per stage */
   float glass[3];
   int32_t glass_ok;
   float blur_crop[4];  /* pixel origin and inverse extent of tiled source */
   float blur_off[16];        /* MFWS_OP_BLUR: up to 8 (du, dv) tap offsets */
   float blur_w[8];           /* MFWS_OP_BLUR: per-tap weights */
   float blur_edr;            /* MFWS_OP_BLUR / CS_BLUR: RGB EDR scale */
   int32_t cs_outside;        /* MFWS_OP_CS_BLUR: outside != 0 */
   int32_t cs_n;              /* MFWS_OP_CS_CAP_DS / CS_BLUR: loop trip count */
   float cs_inv_n2;           /* MFWS_OP_CS_BLUR: 1 / (n*n) or 1 / (m*m) */
   int32_t alpha_off[2];      /* MFWS_FMT_XR10_2P / YCC_2P: plane-1 byte offset in UBO 2+t */
   int32_t alpha_pitch[2];    /* MFWS_FMT_XR10_2P / YCC_2P: plane-1 row pitch in bytes */
   float vb[14];              /* MFWS_OP_VBLUR: VariableBlurUniforms */
   float vb_edr;              /* MFWS_OP_VBLUR: edr_scale */
   float pad_vb;
   float hk[28];              /* MFWS_OP_SDF_DKF / SDF_RIM parameters */
   float sdf_k;               /* MFWS_BLEND_SDFU smoothing width */
   float next_mix[2];         /* how much of the next mip level to take */
   float pad_sdf;
   float copy_rc[4];          /* MFWS_OP_COPY_CLAMP: inclusive clamp rect (x0, y0, x1, y1) */
   float glass_cm[12];        /* MFWS_OP_GLASS_TEX: face_cm0..2 (3x4 rows) */
   float glass_op, glass_mlc; /* MFWS_OP_GLASS_TEX: face_opacity, max_luma_complement */
   int32_t glass_cm_ok, pad_gcm;
   float ycc[2][12];          /* MFWS_FMT_YCC422* / YCC_2P: per texture 3x4 map (Y', Cb, Cr, 1) -> RGB, rows R, G, B */
   float ycc2p[2][4];         /* MFWS_FMT_YCC_2P: c_width / width, c_height / height, c_width - 1, c_height - 1 */
   struct level_params next[2];
};
#define POFF(f) ((int)offsetof(struct draw_params, f))
/* The colour program of texture t: one more block of PARAM_STRIDE bytes per textured stage that has one */
#define CPROG_BYTES (MFWS_CPROG_OPS * 7 * 16)
_Static_assert(CPROG_BYTES <= PARAM_STRIDE, "PARAM_STRIDE too small for a colour program");
_Static_assert(sizeof(struct draw_params) <= PARAM_STRIDE, "PARAM_STRIDE too small");


/* Pipeline fields used by the native compiler and draw adapters. */
#define KEY_BLEND(k) ((unsigned)(((k) >> 25) & 1u))
#define KEY_XR10(k) ((unsigned)(((k) >> 26) & 1u))
#define KEY_XR2P(k) ((unsigned)(((k) >> 41) & 1u))
#define KEY_CPROG(k, s) ((unsigned)(((k) >> ((s) ? 52 : 47)) & 31u))
#define KEY_ONEPASS (1ull << 60) /* the whole key of the pipeline that copies RT0 to RT1 */
static uint32_t g_cprogs[31]; /* opcode lists seen, under g_lock */

#include "color_nir.h"

static nir_shader *
build_fs(uint64_t key)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_fs");
   /* Resolve the two program IDs under g_lock. The builder borrows no global state. */
   const unsigned first = KEY_CPROG(key, 0), second = KEY_CPROG(key, 1);
   pectin_build_fragment(color_builder(&b), key, first ? g_cprogs[first - 1] : 0, second ? g_cprogs[second - 1] : 0);
   return b.shader;
}

/* Pipelines: open-addressed hash on the key */
static const struct mf_render_pipeline *
get_pipe(uint64_t key)
{
   uint32_t h = (uint32_t)((key * 11400714819323198485ull) >> 54);
   struct pipe_slot *s = NULL;
   for (uint32_t i = 0; i < MAX_PIPES; i++) {
      struct pipe_slot *c = &g_pipes[(h + i) & (MAX_PIPES - 1)];
      if (!c->tried || c->key == key) {
         s = c;
         break;
      }
   }
   if (!s)
      return NULL;
   if (!s->tried) {
      s->tried = true;
      s->key = key;
      static const uint8_t comps[3] = { 2, 4, 4 };
      uint64_t t0 = now_us();
      /* RT1 as RGBA16F: the shader then writes 16-bit floats, as the copy job's does; the tile buffer makes them 8 bit */
      static const enum mf_format both[2] = { MF_FORMAT_RGBA16F, MF_FORMAT_RGBA16F };
      s->ok = key == KEY_ONEPASS ? mf_pipeline_compile_targets(&g_dev, build_vs(), build_fs(key), 3, comps, both, 2, 0, &s->p, NULL)
            : KEY_XR2P(key) ? mf_pipeline_compile_xr10_2p(&g_dev, build_vs(), build_fs(key), 3, comps, &s->p, NULL)
            : KEY_XR10(key) ? mf_pipeline_compile_uint(&g_dev, build_vs(), build_fs(key), 3, comps, &s->p, NULL)
                            : mf_pipeline_compile(&g_dev, build_vs(), build_fs(key), 3, comps, false,
                                                  KEY_BLEND(key), &s->p, NULL);
      logf_("mfws: pipeline 0x%010llx %s (%llu us, fs %u QPU instructions)", (unsigned long long)key,
            s->ok ? "compiled" : "FAILED", (unsigned long long)(now_us() - t0), s->ok ? s->p.fs.qpu_count : 0);
   }
   return s->ok ? &s->p : NULL;
}

/* ---- batches ---------------------------------------------------------------- */

static inline bool
has_async_v2(void)
{
   return g_dev.ops == &mf_iokit_ops && ((struct mf_iokit *)g_dev.backend)->has_v2;
}

/* Display completion can update the diagnostic while drawing holds g_lock. */
static uint32_t
mfws_last_kr(const struct mf_iokit *client)
{
   return __atomic_load_n(&client->last_kr, __ATOMIC_RELAXED);
}

static void
wait_slot_locked(int idx)
{
   struct sub_slot *sl = &g_slots[idx];
   if (!sl->pending)
      return;
   sl->pending = false;
   sl->used_big_cache = false;
   struct mf_iokit *kio = (struct mf_iokit *)g_dev.backend;
   uint64_t t0 = now_us();
   bool ok = mf_iokit_wait_seqno(kio, sl->seqno);
   if (ok && sl->submit_ns)
      mf_perf_record_job_latency(mf_perf_now_ns() - sl->submit_ns);
   if (ok && sl->need_post_sync) {
      if (sl->dst_bo.no_post_sync)
         mf_perf_record_sync(0, 0, sl->dst_bo.size, 0, 1);
      else
         ok = mf_iokit_cache_sync(kio, &sl->dst_bo);
   }
   uint64_t dt = now_us() - t0;
   g_stats.submit_us += dt;
   g_stats.wait_us += dt;
   if (!ok) {
      char why[96];
      snprintf(why, sizeof(why), "WAIT_SEQNO failed (kr 0x%x, %u draws, target %ux%u)", mfws_last_kr(kio),
               sl->draws, sl->w, sl->h);
      go_dead(why);
   }
}

static void
wait_all_locked(void)
{
   /* g_cur_slot holds the oldest inflight job (if any); wait in FIFO submission order */
   for (int k = 0; k < NSUB; k++)
      wait_slot_locked((g_cur_slot + k) % NSUB);
}

/* ---- clearfold: a clear-only job becomes the clear of the next pass on its target ----
 * WindowServer clears an offscreen target, renders something else, then draws into the cleared target
 * (load). Submitted as is, the clear is a job of its own (~0.3 ms each, 3 per frame under load). Clear
 * then draws is what a pass with load action CLEAR does, so the clear is held back and the next pass
 * on the same surface begins with it. It is submitted on its own before anything else can see the
 * target: a draw that samples the BO or targets another part of it, a flush (every CPU access, compute
 * dispatch, present and texture release goes through mfws_flush), or a second held clear. */
static struct {
   bool active;
   struct mfws_surface dst;
   float color[4];
   uint64_t gen;   /* the target's content generation before the clear */
} g_pclear;

/* A clear held when the GPU path goes off must not land on what the CPU has drawn since. */
static void
drop_held_clear(void)
{
   g_pclear.active = false;
}
static bool g_pclear_submitting;

static bool submit_batch_locked(bool wait_all);
static bool same_surface(const struct mfws_surface *a, const struct mfws_surface *b);
static void synced_record_locked(void);
static bool begin_locked(const struct mfws_surface *dst, enum mf_load_action load, const float clear_rgba[4]);

static void
pclear_submit_locked(void)
{
   if (!g_pclear.active || g_dead)
      return;
   g_pclear.active = false;
   const struct mfws_surface dst = g_pclear.dst;
   float c[4];
   memcpy(c, g_pclear.color, sizeof(c));
   g_pclear_submitting = true; /* neither job below may be held back in turn */
   if (g_batch.active)
      submit_batch_locked(false);
   if (!g_dead && begin_locked(&dst, MF_LOAD_CLEAR, c))
      submit_batch_locked(false);
   g_pclear_submitting = false;
}

/* the held clear must land before a draw to 'dst' that samples tex[0..ntex) */
static void
pclear_check_draw_locked(const struct mfws_surface *dst, const struct mfws_surface *tex, int ntex)
{
   if (!g_pclear.active)
      return;
   const uint32_t h = g_pclear.dst.handle;
   bool hit = dst->handle == h && !same_surface(dst, &g_pclear.dst);
   for (int t = 0; t < ntex && !hit; t++)
      hit = tex[t].handle == h;
   if (hit)
      pclear_submit_locked();
}

static void
next_slot_locked(void)
{
   g_cur_slot = g_next_slot;
   do
      g_next_slot = (g_next_slot + 1) % NSUB;
   while (g_next_slot == g_parked_slot);
}

static struct mfws_ref
ref_of(const struct mfws_surface *s)
{
   return (struct mfws_ref){ s->handle, s->surface_id };
}

/* Whether the recorded draws of 'b' read the buffer */
static bool
batch_reads(const void *job, struct mfws_ref r)
{
   const struct batch *b = job;
   const uintptr_t home = (uintptr_t)&g_batch;
   for (uint32_t i = 0; i < b->job.bo_count; i++) {
      const uintptr_t at = (uintptr_t)b->job.bos[i];
      const struct mf_bo *bo = at - home < sizeof(g_batch) ? (const struct mf_bo *)((uintptr_t)b + (at - home))
                                                           : b->job.bos[i];
      if (bo->handle != b->dst.handle && pectin_same_memory((struct mfws_ref){ bo->handle, bo->surface_id }, r))
         return true;
   }
   return false;
}

/* The pixels of an image that a draw reads. Unknown: the whole image. */
struct read_area {
   const struct mfws_surface *of;
   struct mf_rect rect;
};

static bool
area_untouched(const void *job, const void *area)
{
   const struct batch *b = job;
   const struct read_area *a = area;
   const struct mfws_surface *t = &b->dst;
   return a && a->of && a->of->handle == t->handle && a->of->va == t->va && a->of->bo_offset == t->bo_offset &&
          a->of->width == t->width && a->of->height == t->height && a->of->pitch == t->pitch &&
          !mf_job_touches(&b->job, &a->rect);
}

/* Whether GPU work that writes 'dst' and reads 'reads' ('area': of reads[0]) can run before 'b' although it was
 * recorded later */
static bool
batch_lets_pass(const struct batch *b, struct mfws_ref dst, const struct mfws_ref *reads, uint32_t nreads,
                const struct read_area *area)
{
   const struct mfws_ref target = ref_of(&b->dst);
   if (mf_perf_tracing())
      mf_perf_trace("B%u/w%d/r%d/a%d", dst.handle, batch_reads(b, dst),
                    (nreads > 0 && pectin_same_memory(reads[0], target)) || (nreads > 1 && pectin_same_memory(reads[1], target)),
                    area_untouched(b, area));
   return pectin_lets_pass(target, b->twin_bo.handle, dst, reads, nreads, b, area, batch_reads, area_untouched);
}

/* Sets the open batch aside for work on the smaller 'dst' (width * height pixels) if the order does not matter. */
static bool
park_locked(struct mfws_ref dst, uint64_t pixels, const struct mfws_ref *reads, uint32_t nreads,
            const struct read_area *area)
{
   const uint64_t mine = (uint64_t)g_batch.dst.width * g_batch.dst.height;
   const struct pectin_batch state = {
      .parked = g_parked.active, .active = g_batch.active, .draws = g_batch.draws != 0, .failed = g_batch.job.failed,
      .second_store = g_batch.job.color1_store, .copy = g_batch.job.has_copy,
      .large_cache = g_big_cache.used_in_batch, .large_upload = g_batch.upload_lg_used != 0,
   };
   if (!pectin_can_park(state, mine, pixels) || !has_async_v2() ||
       !batch_lets_pass(&g_batch, dst, reads, nreads, area) || mfws_off("park"))
      return false;
   g_parked = g_batch;
   g_parked_slot = g_cur_slot;
   g_batch.active = false;
   g_batch.nparts = 0;
   next_slot_locked();
   return true;
}

/* The small batch goes out, and the one that was set aside is open again. */
static void
unpark_locked(void)
{
   if (!g_parked.active)
      return;
   if (g_batch.active)
      submit_batch_locked(false);
   if (!g_parked.active)
      return;   /* a failure has dropped it */
   g_batch = g_parked;
   g_parked.active = false;
   g_parked.nparts = 0;
   g_next_slot = g_cur_slot;
   g_cur_slot = g_parked_slot;
   g_parked_slot = -1;
}

/* Before a draw or clear on 'dst': the open batch is one on 'dst' afterwards, or there is none. */
static void
switch_target_locked(const struct mfws_surface *dst, const struct mfws_surface *tex, int ntex,
                     const struct read_area *area)
{
   struct mfws_ref reads[2];
   uint32_t n = 0;
   for (int t = 0; t < ntex; t++)
      reads[n++] = ref_of(&tex[t]);
   if (g_parked.active) {
      if (same_surface(&g_parked.dst, dst)) {
         unpark_locked();
      } else if (!batch_lets_pass(&g_parked, ref_of(dst), reads, n, area)) {
         unpark_locked();
         submit_batch_locked(false);
      }
   }
   if (g_batch.active && !same_surface(&g_batch.dst, dst) &&
       !park_locked(ref_of(dst), (uint64_t)dst->width * dst->height, reads, n, area))
      submit_batch_locked(false);
}

/* Uploaded client storage may include unwritten texels. Keep the native
 * byte operation here so Rust never borrows those rows as initialized slices. */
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

/* Whether the target already shows what the closing batch draws. Otherwise notes that it will. */
static bool
same_picture_locked(void)
{
   if (!pectin_picture_eligible(g_batch.hash, g_batch.job.load == MF_LOAD_CLEAR, g_batch.nparts,
                                g_batch.job.failed, g_batch.gen_before, g_batch.gen_after) || mfws_off("samepic"))
      return false;
   const struct mfws_surface *t = &g_batch.dst;
   const uint32_t shape[] = { t->va, t->bo_offset, t->width, t->height, t->pitch, (uint32_t)t->fmt, t->alpha_off,
                              t->alpha_pitch, g_batch.draws };
   uint64_t h = hash_bytes(g_batch.hash, shape, sizeof(shape));
   h = hash_bytes(h, g_batch.job.clear_color, sizeof(g_batch.job.clear_color));
   const bool same = pectin_picture_record(g_drawn, t->handle, h, g_batch.gen_before, g_batch.gen_after);
   if (mf_perf_tracing())
      mf_perf_trace("%c%ux%u/h%u/d%u", same ? 'E' : 'e', t->width, t->height, t->handle, g_batch.draws);
   return same;
}

static bool
submit_batch_locked(bool wait_all)
{
   if (wait_all)
      unpark_locked();
   if (!wait_all && g_batch.active && g_batch.draws == 0 && g_batch.job.load == MF_LOAD_CLEAR &&
       !g_pclear.active && !g_pclear_submitting && g_batch.dst.handle && !mfws_off("clearfold")) {
      g_pclear.active = true;
      g_pclear.dst = g_batch.dst;
      g_pclear.gen = g_batch.gen_before;
      memcpy(g_pclear.color, g_batch.job.clear_color, sizeof(g_pclear.color));
      g_batch.active = false;
      g_big_cache.used_in_batch = false;
      mf_job_destroy(&g_batch.job);
      return false;
   }
   if (wait_all && g_pclear.active)
      pclear_submit_locked(); /* flushes: the held clear goes first, then everything is waited for */
   bool had_work = g_batch.active;
   if (!had_work && wait_all) {
      for (int k = 0; k < NSUB; k++)
         if (g_slots[k].pending) { had_work = true; break; }
   }
   const uint64_t perf_t0 = had_work ? mf_perf_now_ns() : 0;
   if (g_batch.active) {
      g_batch.active = false;
      const bool used_big = g_big_cache.used_in_batch;
      g_big_cache.used_in_batch = false;
      if ((g_batch.draws == 0 && g_batch.job.load != MF_LOAD_CLEAR) || same_picture_locked()) {
         mf_job_destroy(&g_batch.job);
      } else {
         struct mf_submit_cl sub;
         const struct mf_job *jb = &g_batch.job;
         const uint64_t target_px = (uint64_t)jb->width * jb->height;
         const uint64_t render_px = mf_job_render_px(jb);
         const int job_load = (int)jb->load;
         mf_perf_record_job(target_px, render_px, job_load);
         const struct sub_slot *const own = &g_slots[g_cur_slot];
         mf_bo_wrote(own->compact, pectin_compact_used(ring_usage()));
         mf_bo_wrote(own->vb, g_batch.vb_used);
         mf_bo_wrote(own->params, g_batch.param_used);
         mf_bo_wrote(own->upload_sm, g_batch.upload_sm_used);
         mf_bo_wrote(own->upload_lg, g_batch.upload_lg_used);
         if (!mf_job_end(&g_batch.job, &sub)) {
            mf_job_destroy(&g_batch.job);
            go_dead("job encoding overflowed");
         } else {
            mf_job_destroy(&g_batch.job);
            if (has_async_v2()) {
               struct mf_iokit *kio = (struct mf_iokit *)g_dev.backend;
               const uint32_t nparts = g_batch.nparts;
               /* Keep GPU-only producers pending until slot reuse or flush. */
               for (int k = 0; k < NSUB; k++) {
                  const int idx = (g_cur_slot + k) % NSUB;
                  const struct sub_slot *slot = &g_slots[idx];
                  if (slot->pending && mf_render_needs_wait(&sub, &slot->dst_bo, slot->need_post_sync))
                     wait_slot_locked(idx);
               }
               if (!g_dead && g_batch.nparts == nparts) {   /* a failed wait gives the parts back */
                  uint64_t t0 = now_us();
                  bool need_post = false;
                  uint64_t seq = mf_iokit_submit_cl_async(kio, &sub, &need_post);
                  uint64_t dt = now_us() - t0;
                  g_stats.submit_us += dt;
                  g_stats.sub_us += dt;
                  g_stats.batches++;
                  if (!seq) {
                     char why[96];
                     snprintf(why, sizeof(why), "SUBMIT_CL2 failed (kr 0x%x, %u draws, target %ux%u)", mfws_last_kr(kio),
                              g_batch.draws, g_batch.dst.width, g_batch.dst.height);
                     go_dead(why);
                  } else {
                     parts_submitted(&g_batch, seq);
                     synced_record_locked();
                     if (!g_batch.job.copy_only)
                        mf_iokit_note_write(g_batch.dst_bo.handle, seq);
                     if (g_batch.twin_bo.handle)
                        mf_iokit_note_write(g_batch.twin_bo.handle, seq);
                     struct sub_slot *sl = &g_slots[g_cur_slot];
                     sl->pending = true;
                     sl->seqno = seq;
                     sl->need_post_sync = need_post;
                     sl->dst_bo = g_batch.dst_bo;
                     sl->used_big_cache = used_big;
                     sl->draws = g_batch.draws;
                     sl->w = g_batch.dst.width;
                     sl->h = g_batch.dst.height;
                     sl->submit_ns = mf_perf_now_ns();
                     sl->ops = g_batch.ops;
                     sl->ntex = g_batch.nforeign;
                     sl->upl_kb = (g_batch.upload_sm_used + g_batch.upload_lg_used) / 1024u;
                     sl->sync_kb = (uint32_t)(g_batch.job.perf_sync_bytes / 1024u);
                     sl->user_sync = sub.prefer_userspace_sync;
                     sl->tex_kb = 0;
                     for (uint32_t i = 0; i < g_batch.nforeign; i++)
                        if (g_batch.foreign[i].handle != g_batch.dst_bo.handle && g_batch.foreign[i].size != ~0u)
                           sl->tex_kb += g_batch.foreign[i].size / 1024u;
                     const int idx = g_last_slot = g_cur_slot;
                     next_slot_locked();
                     if (mf_perf_tracing()) {
                        /* traced frame: the job runs alone, so the wait is its GPU time */
                        for (int k = 1; k <= NSUB; k++)
                           wait_slot_locked((idx + k) % NSUB);
                        const uint64_t tw = mf_perf_now_ns();
                        mf_perf_trace("J%ux%u/h%u/d%u/L%d/r%llu/o%x/t%u/k%u/u%u%s/s%u%c%s:%llu", sl->w, sl->h,
                                      sl->dst_bo.handle, sl->draws, job_load, (unsigned long long)render_px, sl->ops,
                                      sl->ntex, sl->tex_kb, sl->upl_kb, used_big ? "B" : "", sl->sync_kb,
                                      sl->user_sync ? 'U' : 'K', g_batch.blur,
                                      (unsigned long long)((tw - sl->submit_ns) / 1000u));
                     }
                  }
               }
            } else {
               uint64_t t0 = now_us();
               bool ok = g_dev.ops->submit_cl(g_dev.backend, &sub);
               uint64_t dt = now_us() - t0;
               g_stats.submit_us += dt;
               g_stats.sub_us += dt;
               g_stats.batches++;
               if (!ok) {
                  char why[96];
                  snprintf(why, sizeof(why), "SUBMIT_CL failed (kr 0x%x, %u draws, target %ux%u)", mfws_last_kr(&g_kio),
                           g_batch.draws, g_batch.dst.width, g_batch.dst.height);
                  go_dead(why);
               } else {
                  parts_submitted(&g_batch, MF_PART_DONE);
                  synced_record_locked();
               }
            }
         }
      }
   }
   if (wait_all)
      wait_all_locked();
   if (had_work)
      mf_perf_record_mfws(mf_perf_now_ns() - perf_t0);
   return had_work;
}

static bool
flush_locked(void)
{
   return submit_batch_locked(true);
}

static struct { struct mfws_surface src, bgra; } g_twins[12]; /* onepass, under g_lock */
static uint32_t g_twin_next;

static const struct mfws_surface *
twin_of(const struct mfws_surface *dst)
{
   if (!dst->handle || mfws_off("onepass"))
      return NULL;
   for (uint32_t i = 0; i < sizeof(g_twins) / sizeof(g_twins[0]); i++)
      if (g_twins[i].bgra.handle && same_surface(&g_twins[i].src, dst))
         return &g_twins[i].bgra;
   return NULL;
}

static void
twin_surface_locked(const struct mfws_surface *twin, struct mf_surface *surface)
{
   memset(&g_batch.twin_bo, 0, sizeof(g_batch.twin_bo));
   g_batch.twin_bo.handle = twin->handle;
   g_batch.twin_bo.offset = twin->va;
   g_batch.twin_bo.size = twin->len;
   g_batch.twin_bo.no_sync = twin->gpu_clean != 0;
   g_batch.twin_bo.no_post_sync = twin->no_post_sync != 0;
   g_batch.twin_bo.client_mapped = true;
   snprintf(g_batch.twin_bo.name, sizeof(g_batch.twin_bo.name), "ws_bgra");
   mf_surface_init_raster(surface, &g_batch.twin_bo, twin->bo_offset, twin->width, twin->height, twin->pitch,
                          MF_FORMAT_BGRA8_UNORM);
}

static bool
begin_locked(const struct mfws_surface *dst, enum mf_load_action load, const float clear_rgba[4])
{
   /* clearfold: a pass on the held clear's surface starts with that clear (a load becomes it,
    * a new clear replaces it); a pass on another part of its BO lets it go first */
   float held[4];
   uint64_t held_gen = 0;
   if (g_pclear.active && same_surface(dst, &g_pclear.dst)) {
      g_pclear.active = false;
      held_gen = g_pclear.gen;
      if (load == MF_LOAD_LOAD) {
         memcpy(held, g_pclear.color, sizeof(held));
         load = MF_LOAD_CLEAR;
         clear_rgba = held;
      }
   } else if (g_pclear.active && dst->handle == g_pclear.dst.handle) {
      pclear_submit_locked();
   }
   wait_slot_locked(g_cur_slot);
   if (g_dead)
      return false;
   memset(&g_batch.dst_bo, 0, sizeof(g_batch.dst_bo));
   memset(&g_batch.twin_bo, 0, sizeof(g_batch.twin_bo));
   g_batch.dst = *dst;
   g_batch.dst_bo.handle = dst->handle;
   g_batch.dst_bo.offset = dst->va;
   g_batch.dst_bo.size = dst->len;
   g_batch.dst_bo.no_sync = dst->gpu_clean != 0;
   g_batch.dst_bo.no_post_sync = dst->no_post_sync != 0;
   g_batch.dst_bo.client_mapped = dst->handle != 0;
   snprintf(g_batch.dst_bo.name, sizeof(g_batch.dst_bo.name), "ws_target");
   const bool xr2p = dst->fmt == MFWS_FMT_XR10_2P;
   const bool xr_u32 = dst->fmt == MFWS_FMT_XR10 || dst->fmt == MFWS_FMT_XR10_1P || xr2p ||
                       dst->fmt == MFWS_FMT_RG16U;
   mf_surface_init_raster(&g_batch.surf, &g_batch.dst_bo, dst->bo_offset, dst->width, dst->height, dst->pitch,
                          dst->fmt == MFWS_FMT_RGBA8     ? MF_FORMAT_RGBA8_UNORM
                          : xr_u32                       ? MF_FORMAT_R32_UINT
                          : dst->fmt == MFWS_FMT_RGBA16F ? MF_FORMAT_RGBA16F
                          : dst->fmt == MFWS_FMT_BGR10A2   ? MF_FORMAT_BGR10A2_UNORM
                                                         : MF_FORMAT_BGRA8_UNORM);
   struct mf_surface surf1;
   /* A BGRA8 target needs no second render target: copy_locked stores its tiles twice. */
   const struct mfws_surface *twin = dst->fmt == MFWS_FMT_RGBA16F ? twin_of(dst) : NULL;
   if (twin)
      twin_surface_locked(twin, &surf1);
   if (xr2p)
      mf_surface_init_raster(&surf1, &g_batch.dst_bo, dst->bo_offset + dst->alpha_off, dst->width, dst->height,
                             dst->alpha_pitch, MF_FORMAT_R8_UINT);
   if (!mf_job_begin_pooled_mrt(&g_dev, &g_batch.job, &g_slots[g_cur_slot].pool, &g_batch.surf,
                                xr2p || twin ? &surf1 : NULL, load, clear_rgba)) {
      mf_job_destroy(&g_batch.job);
      go_dead("job begin failed");
      return false;
   }
   g_batch.job.color1_out = twin != NULL;
   g_batch.job.render_bbox_only = (load == MF_LOAD_LOAD);
   g_batch.job.tile_cover = load == MF_LOAD_LOAD && !mfws_off("tilecover");
   g_batch.active = true;
   g_batch.gen_before = held_gen ? held_gen : dst->gen;
   g_batch.gen_after = 0;
   g_batch.hash = pectin_picture_start(dst->surface_id, dst->width, dst->height);
   g_batch.nforeign = 0;
   g_batch.vb_used = g_batch.param_used = 0;
   g_batch.upload_sm_used = g_batch.upload_lg_used = 0;
   g_batch.nuploads = 0;
   g_batch.draws = 0;
   g_batch.ops = 0;
   g_batch.blur[0] = 0;
   return true;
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

static bool
synced_at(const struct mfws_surface *s)
{
   return pectin_synced_at(&g_synced, (struct pectin_content){s->handle, s->va, s->gen});
}

static void
synced_record_locked(void)
{
   if (mfws_off("synctrack"))
      return;
   for (uint32_t i = 0; i < g_batch.nforeign; i++) {
      const struct mf_bo *b = &g_batch.foreign[i];
      const uint64_t gen = g_batch.foreign_gen[i];
      pectin_synced_record(&g_synced, (struct pectin_content){b->handle, b->offset, gen},
                           b->no_sync, g_batch.dst_bo.handle);
   }
}

/* a sampled texture needs no pre-sync: GPU-clean, or already synced at this content */
static bool
tex_clean(const struct mfws_surface *s)
{
   return s->gpu_clean || (synced_at(s) && !mfws_off("synctrack"));
}

static struct mf_bo *
foreign_bo(const struct mfws_surface *s)
{
   for (uint32_t i = 0; i < g_batch.nforeign; i++)
      if (g_batch.foreign[i].handle == s->handle && g_batch.foreign[i].offset == s->va) {
         if (s->len > g_batch.foreign[i].size)
            g_batch.foreign[i].size = s->len;
         if (!tex_clean(s))
            g_batch.foreign[i].no_sync = false;
         if (g_batch.foreign_gen[i] != s->gen)
            g_batch.foreign_gen[i] = 0; /* sampled at two contents: record neither */
         return &g_batch.foreign[i];
      }
   if (g_batch.nforeign >= MAX_FOREIGN)
      return NULL;
   g_batch.foreign_gen[g_batch.nforeign] = s->gen;
   struct mf_bo *b = &g_batch.foreign[g_batch.nforeign++];
   memset(b, 0, sizeof(*b));
   b->handle = s->handle;
   b->offset = s->va;
   b->size = s->len;
   b->no_sync = tex_clean(s);
   b->no_post_sync = true;
   b->client_mapped = s->handle != 0;
   b->surface_id = s->surface_id;
   snprintf(b->name, sizeof(b->name), "ws_tex");
   return b;
}

// All staged textures are CPU snapshots. The same allocation may have
// different contents even between adjacent draws in one command buffer.
static struct upload_ent
snapshot(const struct mfws_surface *s, int fmt, struct mf_bo *bo, uint32_t off,
         uint32_t pitch, uint32_t aoff, uint32_t apitch)
{
   const bool second = mfws_fmt_has_plane1(fmt);
   return (struct upload_ent){
      .cpu = s->cpu, .alpha_cpu = second ? s->alpha_cpu : NULL,
      .width = s->width, .height = s->height, .src_pitch = s->pitch,
      .alpha_src_pitch = second ? s->alpha_pitch : 0,
      .second_width = second ? plane1_row_bytes(s, fmt) : 0,
      .second_rows = second ? plane1_rows(s, fmt) : 0,
      .fmt = fmt, .bo = bo, .off = off, .dst_pitch = pitch,
      .alpha_off = aoff, .alpha_dst_pitch = apitch,
   };
}

static bool
same_source(const struct upload_ent *e, const struct mfws_surface *s, int fmt)
{
   return e->bo && e->cpu == s->cpu && e->fmt == fmt &&
          e->width == s->width && e->height == s->height && e->src_pitch == s->pitch &&
          (!mfws_fmt_has_plane1(fmt) ||
           (e->alpha_cpu == s->alpha_cpu && e->alpha_src_pitch == s->alpha_pitch &&
            e->second_width == plane1_row_bytes(s, fmt) && e->second_rows == plane1_rows(s, fmt)));
}

static bool
unchanged(const struct upload_ent *e, const struct mfws_surface *s)
{
   // Use only current client pointers. Packed storage is owned by this
   // slot, with layout and bounds fixed at allocation, and read-only to V3D.
   const uint8_t *packed = (const uint8_t *)e->bo->map + e->off;
   return pectin_same_rows(packed, e->dst_pitch, s->cpu, s->pitch, e->width * pectin_fmt_bpp(e->fmt), e->height) &&
          (!e->second_rows || pectin_same_rows(packed + e->alpha_off, e->alpha_dst_pitch, s->alpha_cpu,
                                         s->alpha_pitch, e->second_width, e->second_rows));
}

static struct mf_bo *
stage_big_cache(const struct mfws_surface *s, int fmt, bool miss, uint32_t *out_off, uint32_t *out_pitch,
                uint32_t *out_aoff, uint32_t *out_apitch)
{
   if (!miss) {
      g_big_cache.used_in_batch = true;
      *out_off = 0;
      *out_pitch = g_big_cache.snapshot.dst_pitch;
      *out_aoff = g_big_cache.snapshot.alpha_off;
      *out_apitch = g_big_cache.snapshot.alpha_dst_pitch;
      return g_big_cache.bo;
   }
   uint32_t dst_pitch = 0, aoff = 0, apitch = 0;
   const uint64_t need = upload_bytes_need(s, fmt, &dst_pitch, &aoff, &apitch);
   const uint32_t alloc_sz = pectin_cache_capacity(need);
   if (!alloc_sz)
      return NULL;
   g_big_cache.snapshot = (struct upload_ent){0};
   if (!g_big_cache.bo || g_big_cache.cap < need) {
      if (g_big_cache.bo) {
         mf_bo_destroy(&g_dev, g_big_cache.bo);
         g_big_cache.bo = NULL;
         g_big_cache.cap = 0;
      }
      g_big_cache.bo = mf_bo_create(&g_dev, alloc_sz, "mfws_big_cache");
      if (!g_big_cache.bo || !g_big_cache.bo->map) {
         logf_("mfws: big cache BO (%u bytes) alloc failed", alloc_sz);
         if (g_big_cache.bo) {
            mf_bo_destroy(&g_dev, g_big_cache.bo);
            g_big_cache.bo = NULL;
         }
         return NULL;
      }
      g_big_cache.bo->no_sync = true;
      g_big_cache.cap = alloc_sz;
      logf_("mfws: big cache BO allocated (%u MiB)", alloc_sz >> 20);
   }
   copy_surface_planes((uint8_t *)g_big_cache.bo->map, s, fmt, dst_pitch, aoff, apitch);
   if (g_dev.ops == &mf_iokit_ops && !mf_iokit_cache_sync((struct mf_iokit *)g_dev.backend, g_big_cache.bo))
      return NULL;
   g_big_cache.snapshot = snapshot(s, fmt, g_big_cache.bo, 0, dst_pitch, aoff, apitch);
   g_big_cache.used_in_batch = true;
   *out_off = 0;
   *out_pitch = dst_pitch;
   *out_aoff = aoff;
   *out_apitch = apitch;
   return g_big_cache.bo;
}

static const struct upload_ent *
find_upload(const struct mfws_surface *s, int fmt)
{
   for (uint32_t i = g_batch.nuploads; i; --i) {
      const struct upload_ent *e = &g_batch.uploads[i - 1];
      if (same_source(e, s, fmt)) return unchanged(e, s) ? e : NULL;
   }
   return NULL;
}

static struct mf_bo *
ensure_upload_bo(int slot, bool large)
{
   struct sub_slot *sl = &g_slots[slot];
   if (large) {
      if (g_batch.upload_lg_used)
         return sl->upload_lg;
      const uint32_t i = g_large_next;
      if (g_large[i].bo && g_slots[g_large[i].slot].upload_lg == g_large[i].bo) {
         wait_slot_locked(g_large[i].slot);
         g_slots[g_large[i].slot].upload_lg = NULL;
      }
      if (!g_large[i].bo)
         g_large[i].bo = mf_bo_create(&g_dev, UPLOAD_LG_SIZE, "mfws_upload_lg");
      if (!g_large[i].bo) {
         logf_("mfws: large upload BO (%u bytes) alloc failed", UPLOAD_LG_SIZE);
         return NULL;
      }
      g_large[i].slot = slot;
      g_large_next = (i + 1) % NLARGE;
      return sl->upload_lg = g_large[i].bo;
   }
   if (!sl->upload_sm_tried) {
      sl->upload_sm_tried = true;
      sl->upload_sm = mf_bo_create(&g_dev, UPLOAD_SM_SIZE, "mfws_upload_sm");
      if (!sl->upload_sm)
         logf_("mfws: small upload BO (%u bytes) alloc failed", UPLOAD_SM_SIZE);
   }
   return sl->upload_sm;
}

static struct mf_bo *
stage_upload(const struct mfws_surface *s, int fmt, bool pack_small, uint32_t *out_off, uint32_t *out_pitch,
             uint32_t *out_aoff, uint32_t *out_apitch)
{
   const struct upload_ent *hit = find_upload(s, fmt);
   if (hit) {
      *out_off = hit->off;
      *out_pitch = hit->dst_pitch;
      *out_aoff = hit->alpha_off;
      *out_apitch = hit->alpha_dst_pitch;
      return hit->bo;
   }
   uint32_t dst_pitch = 0, aoff = 0, apitch = 0;
   const uint32_t need = (uint32_t)upload_bytes_need(s, fmt, &dst_pitch, &aoff, &apitch);
   const struct pectin_placement plan = pectin_upload_placement(ring_usage(), need, pack_small);
   if (!plan.valid)
      return NULL;
   uint32_t *used = plan.large ? &g_batch.upload_lg_used : &g_batch.upload_sm_used;
   struct mf_bo *bo = plan.compact ? g_slots[g_cur_slot].compact : ensure_upload_bo(g_cur_slot, plan.large);
   if (!bo || !bo->map)
      return NULL;
   const uint32_t off = plan.offset;
   copy_surface_planes((uint8_t *)bo->map + off, s, fmt, dst_pitch, aoff, apitch);
   *used += need;
   if (g_batch.nuploads < MAX_UPLOADS) {
      g_batch.uploads[g_batch.nuploads++] = snapshot(s, fmt, bo, off, dst_pitch, aoff, apitch);
   }
   *out_off = off;
   *out_pitch = dst_pitch;
   *out_aoff = aoff;
   *out_apitch = apitch;
   return bo;
}

/* what sample_ycc2p takes for granted about the map to RGB; true for every Y'CbCr matrix */
static bool
ycc2p_plain(const float m[12])
{
   return m[0] == m[4] && m[0] == m[8] && m[1] == 0.0f && m[10] == 0.0f;
}

#include "pipeline.h"

static bool
same_surface(const struct mfws_surface *a, const struct mfws_surface *b)
{
   return a->handle == b->handle && a->va == b->va && a->bo_offset == b->bo_offset && a->width == b->width &&
          a->height == b->height && a->pitch == b->pitch && a->fmt == b->fmt &&
          a->alpha_off == b->alpha_off && a->alpha_pitch == b->alpha_pitch;
}

static int
decline(const char *why, const struct mfws_draw *d)
{
   if (g_decline_logged < 32) {
      g_decline_logged++;
      logf_("mfws: declined #%u (%s): fs=%d op=%d in=[%d,%d] dst=%ux%u fmt=%d h=%u len=%u "
            "t0=%ux%u fmt=%d h=%u cpu=%d len=%u t1=%ux%u fmt=%d h=%u cpu=%d",
            g_decline_logged, why, d->fs, d->op, d->in[0], d->in[1],
            d->dst.width, d->dst.height, d->dst.fmt, d->dst.handle, d->dst.len,
            d->tex[0].width, d->tex[0].height, d->tex[0].fmt, d->tex[0].handle, d->tex[0].cpu != NULL, d->tex[0].len,
            d->tex[1].width, d->tex[1].height, d->tex[1].fmt, d->tex[1].handle, d->tex[1].cpu != NULL);
   }
   return 0;
}

struct blur_region {
   uint32_t x, y, w, h, size;
};

#include "geometry.h"

static int
draw_locked(const struct mfws_draw *d)
{
   struct stage_draw n;
   if (!normalise(d, &n) || d->blend < MFWS_BLEND_NONE || d->blend > MFWS_BLEND_ADC)
      return decline("normalise/blend", d);
   const int ntex = n.ntex;
   const int dfmt = d->dst.fmt;
   const bool xr2p = dfmt == MFWS_FMT_XR10_2P;
   const bool xr1p = dfmt == MFWS_FMT_XR10_1P;
   const bool xr = dfmt == MFWS_FMT_XR10 || xr2p || xr1p;
   const bool f16 = dfmt == MFWS_FMT_RGBA16F;
   const char *reason = validate_target(d, &n);
   if (reason)
      return decline(reason, d);
   /* first, as the sizes below depend on what the batch has uploaded */
   struct read_area area = { 0 };
   if (n.op == MFWS_OP_IMG || n.op == MFWS_OP_BLUR)
      read_area(d, n.op == MFWS_OP_BLUR, &area);
   switch_target_locked(&d->dst, d->tex, ntex, &area);
   if (g_dead)
      return 0;
   struct pectin_reservation reservation = {0};
   bool staged[2] = { false, false };
   bool use_big[2] = { false, false };
   bool big_miss = false;
   int nbig = 0;
   for (int t = 0; t < ntex; t++) {
      if (!n.used[t])
         continue;
      const struct mfws_surface *ts = &d->tex[t];
      reason = validate_texture(d, &n, t);
      if (reason)
         return decline(reason, d);
      if (!ts->handle) {
         const uint64_t need = upload_bytes_need(ts, n.fmt[t], NULL, NULL, NULL);
         if (need == 0 || need > BIG_CACHE_MAX)
            return decline("tex-too-big", d);
         staged[t] = true;
         if (need > UPLOAD_LG_SIZE) {
            if (nbig > 0)
               return decline("two-big-tex", d);
            use_big[t] = true;
            nbig++;
            const struct upload_ent *cached = &g_big_cache.snapshot;
            big_miss = !same_source(cached, ts, n.fmt[t]) || !unchanged(cached, ts);
         } else {
            const bool hit = g_batch.active && find_upload(ts, n.fmt[t]);
            reservation = pectin_reserve(reservation, (uint32_t)need, hit);
         }
      }
   }
   if (!pectin_ring_fits(reservation))
      return decline("upload-ring-cap", d);
   const uint8_t *st = d->blend_state;
   const struct pectin_raster bl = raster_plan(d, VB_SIZE / (3 * VERTEX_STRIDE));
   if (bl.status != PECTIN_DRAW)
      return bl.status == PECTIN_SKIP;
   const int hw = bl.hw, sb = bl.sb;
   const uint8_t wdis = bl.wdis;
   const unsigned wm = bl.wm;
   const uint32_t ntri = bl.ntri, vbytes = ntri * 3 * VERTEX_STRIDE;

   const uint64_t key = pipeline_key(d, &n, hw, sb);
   struct blur_region crop = {0};
   const bool tiled = n.op == MFWS_OP_BLUR && blur_region(d, &crop) &&
                      !(g_batch.active && same_surface(&g_batch.dst, &d->dst) &&
                        (g_batch.ops & (1u << MFWS_OP_BLUR)));
   uint32_t cp_blocks;
   const uint64_t cp_key = texture_keys(g_cprogs, d, &n, &cp_blocks);
   const uint32_t param_need = PARAM_STRIDE * (1 + cp_blocks);
   const struct mf_render_pipeline *p = get_pipe(key | cp_key |
                                                 (uint64_t)((f16 && d->unbounded) ? 1u : 0u) << 44 |
                                                 (uint64_t)tiled << 46);
   if (!p)
      return decline("pipe-compile", d);

   /* batch: drain everything before overwriting big_cache; otherwise pipeline asynchronously on v2 */
   bool big_in_use = g_big_cache.used_in_batch;
   for (int i = 0; i < NSUB; i++)
      big_in_use = big_in_use || g_slots[i].used_big_cache;
   if (big_miss && big_in_use) {
      submit_batch_locked(true);
   } else if (g_batch.active && (g_batch.job.color1_store || g_batch.job.has_copy ||
                                 pectin_rings_full(ring_usage(), reservation, vbytes, param_need, g_batch.nforeign) ||
                                 !mf_job_has_room(&g_batch.job, 1024, 4096) ||
                                 !draw_fits(vbytes, param_need))) {
      submit_batch_locked(false);
   }
   if (g_dead)
      return 0;
   /* clearfold: after the switch above (which may just have held a clear back) */
   pclear_check_draw_locked(&d->dst, d->tex, ntex);
   if (g_dead)
      return 0;
   if (!g_batch.active) {
      if (!begin_locked(&d->dst, MF_LOAD_LOAD, NULL))
         return decline("begin-batch", d);
      /* the target itself is a foreign BO too, so textures never alias it */
   }

   // An entire draw that fits in the smaller ring never needs the 10 MiB
   // allocation. Otherwise retain the per-source split checked above.
   const bool pack_small = pectin_pack_small(reservation, g_batch.upload_sm_used);
   struct mf_bo *tb[2] = { NULL, NULL };
   uint32_t tb_off[2] = { 0, 0 };
   uint32_t tex_pitch[2] = { 0, 0 };
   uint32_t tex_aoff[2] = { 0, 0 };
   uint32_t tex_apitch[2] = { 0, 0 };
   for (int t = 0; t < ntex; t++) {
      if (!n.used[t])
         continue;
      if (use_big[t]) {
         tb[t] = stage_big_cache(&d->tex[t], n.fmt[t], big_miss, &tb_off[t], &tex_pitch[t], &tex_aoff[t],
                                 &tex_apitch[t]);
      } else if (staged[t]) {
         tb[t] = stage_upload(&d->tex[t], n.fmt[t], pack_small, &tb_off[t], &tex_pitch[t], &tex_aoff[t], &tex_apitch[t]);
      } else {
         tb[t] = foreign_bo(&d->tex[t]);
         tb_off[t] = d->tex[t].bo_offset;
         tex_pitch[t] = d->tex[t].pitch;
         tex_aoff[t] = d->tex[t].alpha_off;
         tex_apitch[t] = d->tex[t].alpha_pitch;
      }
      if (!tb[t]) {
         flush_locked();
         return decline("stage-or-foreign", d);
      }
   }

   /* vertices */
   const struct draw_streams streams = draw_streams(vbytes, param_need);
   struct mf_bo *vb = streams.vertex;
   struct mf_bo *params = streams.params;
   float *vp = (float *)((uint8_t *)vb->map + g_batch.vb_used);
   struct mf_rect clip = { bl.x0, bl.y0, bl.x1, bl.y1 };
   const uint32_t nv = emit_vertices(d, vp, &clip);
   if (!nv)
      return 1;
   const int x0 = clip.x0, y0 = clip.y0, x1 = clip.x1, y1 = clip.y1;

   /* texture parameters */
   struct draw_params *dp = (struct draw_params *)((uint8_t *)params->map + streams.param_offset);
   memset(dp, 0, PARAM_STRIDE);
   for (int t = 0; t < ntex; t++) {
      if (!n.used[t])
         continue;
      const struct mfws_surface *s = &d->tex[t];
      struct tex_params *tp = &dp->tex[t];
      const uint32_t tw = (n.op == MFWS_OP_VBLUR && t == 0) ? (s->width - 1u) : s->width;
      const uint32_t th = (n.op == MFWS_OP_VBLUR && t == 0) ? (s->height - 1u) : s->height;
      tp->sx = s->normalized ? (float)tw : 1.0f;
      tp->sy = s->normalized ? (float)th : 1.0f;
      tp->fw = (float)tw;
      tp->fh = (float)th;
      tp->w = (int32_t)tw;
      tp->h = (int32_t)th;
      tp->pitch = (int32_t)tex_pitch[t];
      if (s->next_mix > 0.0f) {
         dp->next[t] = (struct level_params){ (int32_t)s->next_width, (int32_t)s->next_height, (int32_t)s->next_pitch,
                                              (int32_t)s->next_offset };
         dp->next_mix[t] = s->next_mix;
      }
      dp->alpha_off[t] = (int32_t)tex_aoff[t];
      dp->alpha_pitch[t] = (int32_t)tex_apitch[t];
      if (mfws_fmt_is_ycc(n.fmt[t]))
         memcpy(dp->ycc[t], s->ycc, sizeof(dp->ycc[t]));
      if (mfws_fmt_ycc_planes(n.fmt[t])) {
         dp->ycc2p[t][0] = (float)s->c_width / (float)s->width;
         dp->ycc2p[t][1] = (float)s->c_height / (float)s->height;
         dp->ycc2p[t][2] = (float)(s->c_width - 1u);
         dp->ycc2p[t][3] = (float)(s->c_height - 1u);
         tp->last2 = (int32_t)(((s->width - 1u) * (n.fmt[t] == MFWS_FMT_X420 ? 2u : 1u)) & ~3u) - 4;
      }
   }
   for (int t = 0, k = 1; t < ntex; t++)
      if (KEY_CPROG(cp_key, t))
         memcpy((uint8_t *)dp + PARAM_STRIDE * k++, d->tex[t].cparams, CPROG_BYTES);
   for (int k = 0; k < 6; k++)
      dp->blend[k] = st[k];
   dp->blend[6] = (int32_t)wm;
   if (n.op == MFWS_OP_BVC || n.op == MFWS_OP_VCM) {
      memcpy(dp->vcm, d->vcm, sizeof(dp->vcm));
      memcpy(dp->vcm_p, d->vcm_p, sizeof(dp->vcm_p));
      dp->vcm_ok = d->vcm_ok != 0;
   }
   if (sb == SB_VCM) {
      memcpy(dp->bvcm, d->bvcm, sizeof(dp->bvcm));
      memcpy(dp->bvcm_p, d->bvcm_p, sizeof(dp->bvcm_p));
      dp->bvcm_ok = d->bvcm_ok != 0;
   }
   memcpy(dp->tf, d->tf, sizeof(dp->tf));
   memcpy(dp->st, d->st, sizeof(dp->st));
   memcpy(dp->glass, d->glass, sizeof(dp->glass));
   dp->glass_ok = d->glass_ok != 0;
   if (n.op == MFWS_OP_GLASS_TEX) {
      memcpy(dp->glass_cm, d->glass_cm, sizeof(dp->glass_cm));
      dp->glass_op = d->glass_op;
      dp->glass_mlc = d->glass_mlc;
      dp->glass_cm_ok = d->glass_cm_ok != 0;
      dp->cs_n = 4;
   }
   if (n.op == MFWS_OP_BLUR || n.op == MFWS_OP_CS_CAP_DS || n.op == MFWS_OP_CS_BLUR) {
      memcpy(dp->blur_off, d->blur_off, sizeof(dp->blur_off));
      memcpy(dp->blur_w, d->blur_w, sizeof(dp->blur_w));
      dp->blur_edr = d->blur_edr;
      if (n.op == MFWS_OP_BLUR) {
         dp->cs_n = d->blur_taps;
      } else if (n.op == MFWS_OP_CS_CAP_DS) {
         dp->cs_n = d->copy_edge == 1 ? 4 : 16;
      } else if (n.op == MFWS_OP_CS_BLUR) {
         dp->cs_outside = d->copy_edge ? 1 : 0;
         if (d->blur_taps >= 1 && d->blur_taps <= 8) {
            dp->cs_n = d->blur_taps * 2;
         } else if (d->blur_taps >= 102) {
            int dn = d->blur_taps - 100;
            dp->cs_n = (dn & 1) ? dn : (dn / 2);
            dp->cs_inv_n2 = 1.0f / (float)(dp->cs_n * dp->cs_n);
         }
      }
   }
   if (n.op == MFWS_OP_VBLUR) {
      memcpy(dp->vb, d->vb, sizeof(dp->vb));
      dp->vb_edr = d->vb_edr;
   }
   if (d->texfn == MFWS_TF_CM4) {
      memcpy(dp->hk, d->hk, 20 * sizeof(float));
   } else if (n.op == MFWS_OP_SDF_OUT || n.op == MFWS_OP_SDF_RIM || n.op == MFWS_OP_SDF_DKF) {
      memcpy(dp->hk, d->hk, sizeof(dp->hk));
      dp->sdf_k = d->sdf_k;
   }
   if (n.op == MFWS_OP_COPY_CLAMP || n.op == MFWS_OP_CS_BLUR || n.op == MFWS_OP_HDR_BACKDROP_QUARTER)
      memcpy(dp->copy_rc, d->copy_rc, sizeof(dp->copy_rc));

   struct mf_draw md;
   memset(&md, 0, sizeof(md));
   struct mf_surface uif;
   if (tiled) {
      /* v1 TFU is synchronous and independent of the v2 CL queue. Wait
       * only for the producer of this source. begin_locked already retired
       * the preceding user of this slot. */
      for (int i = 0; i < NSUB; i++)
         if (g_slots[i].pending && g_slots[i].dst_bo.handle == tb[0]->handle)
            wait_slot_locked(i);
      if (g_dead)
         return 0;
      struct mf_bo **bo = &g_slots[g_cur_slot].blur_uif;
      if (!*bo || (*bo)->size < crop.size) {
         if (*bo)
            mf_bo_destroy(&g_dev, *bo);
         *bo = mf_bo_create_ex(&g_dev, crop.size, "mfws_blur", false);
         if (!*bo)
            return decline("blur-uif-alloc", d);
         (*bo)->no_sync = true;
      }
      struct mf_surface raster;
      struct mf_submit_tfu tfu;
      uint32_t offset = tb_off[0] + crop.y * tex_pitch[0] + crop.x * 8;
      mf_surface_init_raster(&raster, tb[0], offset, crop.w, crop.h, tex_pitch[0], MF_FORMAT_RGBA16F);
      mf_surface_init_uif(&uif, *bo, 0, crop.w, crop.h, MF_FORMAT_RGBA16F);
      if (!mf_tfu_raster_to_uif(&g_dev, &raster, &uif, &tfu) ||
          !g_dev.ops->submit_tfu(g_dev.backend, &tfu))
         return decline("blur-uif-copy", d);
      dp->blur_crop[0] = crop.x; dp->blur_crop[1] = crop.y;
      dp->blur_crop[2] = 1.0f / crop.w; dp->blur_crop[3] = 1.0f / crop.h;
      md.num_textures = 1;
      md.textures[0] = (struct mf_texture_binding){ .surface = &uif, .linear_filter = true, .clamp_to_edge = true };
   }
   md.pipeline = p;
   md.vb.bo = vb;
   md.vb.offset = 0;
   md.vb.stride = VERTEX_STRIDE;
   md.attr_offsets[0] = 0;
   md.attr_offsets[1] = 8;
   md.attr_offsets[2] = 24;
   md.first_vertex = g_batch.vb_used / VERTEX_STRIDE;
   md.vertex_count = nv;
   /* NIR UBO index i is ubo_bo[i] (the compiler reserves unit 0 for plain uniforms) */
   md.ubo_bo[1] = params;
   md.ubo_offset[1] = streams.param_offset;
   md.ubo_bo[2] = tb[0];
   md.ubo_offset[2] = tb_off[0];
   md.ubo_bo[3] = tb[1];
   md.ubo_offset[3] = tb_off[1];
   md.vp_x = 0.0f;
   md.vp_y = 0.0f;
   md.vp_w = (float)d->dst.width;
   md.vp_h = (float)d->dst.height;
   md.has_scissor = true;
   md.write_disable = wdis;
   if (bl.custom) {
      md.blend_custom = true;
      md.blend_src_rgb = (uint8_t)bl.f[0];
      md.blend_dst_rgb = (uint8_t)bl.f[1];
      md.blend_mode_rgb = (uint8_t)bl.f[2];
      md.blend_src_a = (uint8_t)bl.f[3];
      md.blend_dst_a = (uint8_t)bl.f[4];
      md.blend_mode_a = (uint8_t)bl.f[5];
   }
   md.sc_x0 = (uint32_t)x0;
   md.sc_y0 = (uint32_t)y0;
   md.sc_x1 = (uint32_t)x1;
   md.sc_y1 = (uint32_t)y1;
   if (g_batch.hash) {
      const uint64_t what[] = { key, wdis, (uint64_t)(uint32_t)x0 << 32 | (uint32_t)y0,
                                (uint64_t)(uint32_t)x1 << 32 | (uint32_t)y1, nv, bl.custom };
      uint64_t h = tiled ? 0 : hash_bytes(g_batch.hash, what, sizeof(what));
      if (bl.custom && h)
         h = hash_bytes(h, bl.f, sizeof(bl.f));
      for (int t = 0; t < ntex && h; t++) {
         const struct mfws_surface *s = &d->tex[t];
         if (!n.used[t])
            continue;
         if (!pectin_picture_source(use_big[t], staged[t], mfws_fmt_has_plane1(n.fmt[t]),
                                    !staged[t] && s->gen && s->gpu_clean)) {
            h = 0;
         } else if (staged[t]) {
            for (uint32_t y = 0; y < s->height; y++)
               h = hash_bytes(h, (const uint8_t *)tb[t]->map + tb_off[t] + (size_t)y * tex_pitch[t],
                              (size_t)s->width * pectin_fmt_bpp(n.fmt[t]));
         } else {
            const uint64_t source[] = { s->handle, s->va, s->bo_offset, s->gen };
            h = hash_bytes(h, source, sizeof(source));
         }
      }
      if (h) {
         h = hash_bytes(h, vp, (size_t)nv * VERTEX_STRIDE);
         h = hash_bytes(h, dp, param_need);
      }
      g_batch.hash = h;
   }
   if (!mf_job_draw(&g_batch.job, &md)) {
      go_dead("draw encoding failed");
      g_batch.active = false;
      mf_job_destroy(&g_batch.job);
      return 0; /* this draw goes to the CPU; earlier ones in the batch are lost */
   }
   /* opaque: no blending, every channel written, no fragment dropped, and the shader does not read the target */
   cover_locked(d, ntri, hw == 0 && sb == SB_HW && wdis == 0 && !xr &&
                         (n.op == MFWS_OP_COLOR || n.op == MFWS_OP_IMG || n.op == MFWS_OP_COPY_CLAMP) &&
                         n.in[0] != MFWS_IN_DST && n.in[1] != MFWS_IN_DST, x0, y0, x1, y1);
   g_batch.vb_used += nv * VERTEX_STRIDE;
   g_batch.param_used += param_need;
   g_batch.draws++;
   if (n.op == MFWS_OP_BLUR && !(g_batch.ops & (1u << MFWS_OP_BLUR))) {
      float reach = 0.0f;
      for (int k = 0; k < d->blur_taps && k < 8; k++) {
         const float ox = fabsf(d->blur_off[2 * k]) * (float)d->tex[0].width;
         const float oy = fabsf(d->blur_off[2 * k + 1]) * (float)d->tex[0].height;
         reach = fmaxf(reach, fmaxf(ox, oy));
      }
      snprintf(g_batch.blur, sizeof(g_batch.blur), "/b%dx%d:%ux%u:%dx%d:%d/%c%ux%u-g%u-l%u-f%u", d->blur_taps, d->blur_sym,
               d->tex[0].width, d->tex[0].height, x1 - x0, y1 - y0, (int)(reach + 0.5f),
               tiled ? 'T' : 'R', crop.w, crop.h, (unsigned)d->tex[0].gpu_clean,
               (unsigned)d->tex[0].linear, (unsigned)d->tex[0].fmt);
   }
   g_batch.ops |= 1u << (n.op & 31);
   g_stats.draws++;
   g_stats.tris += nv / 3;
   return 1;
}

int
mfws_draw(uint32_t conn, const struct mfws_draw *d)
{
   if (!mfws_enabled())
      return 0;
   pthread_mutex_lock(&g_lock);
   int r = 0;
   if (init_locked(conn))
      r = draw_locked(d);
   if (!r) {
      g_stats.declined++;
      flush_locked();
   }
   pthread_mutex_unlock(&g_lock);
   return r;
}

int
mfws_draw_alone(uint32_t conn, const struct mfws_draw *d, uint64_t *seq)
{
   *seq = 0;
   if (!mfws_enabled())
      return 0;
   pthread_mutex_lock(&g_lock);
   int r = 0;
   if (g_batch.active || g_parked.active) {
      r = MFWS_OPEN;
   } else if (init_locked(conn)) {
      r = draw_locked(d);
      if (g_batch.active) {
         submit_batch_locked(false);
         const struct sub_slot *sl = &g_slots[g_last_slot];
         if (g_dead)
            r = 0;
         else if (r && has_async_v2() && sl->pending)
            *seq = sl->seqno;
      }
   }
   pthread_mutex_unlock(&g_lock);
   return r;
}

void
mfws_wrote(uint32_t handle, uint64_t gen)
{
   pthread_mutex_lock(&g_lock);
   if (g_batch.active && g_batch.dst.handle == handle)
      g_batch.gen_after = gen;
   pthread_mutex_unlock(&g_lock);
}

void
mfws_onepass_pair(const struct mfws_surface *src, const struct mfws_surface *bgra)
{
   pthread_mutex_lock(&g_lock);
   uint32_t at = ~0u;
   for (uint32_t i = 0; i < sizeof(g_twins) / sizeof(g_twins[0]); i++)
      if (g_twins[i].bgra.handle && g_twins[i].src.handle == src->handle && g_twins[i].src.va == src->va)
         at = i;
   const bool ok = bgra->handle && (src->fmt == MFWS_FMT_RGBA16F || src->fmt == MFWS_FMT_BGRA8) && bgra->fmt == MFWS_FMT_BGRA8 && bgra->bpp == 4 &&
                   bgra->width == src->width && bgra->height == src->height && bgra->handle != src->handle &&
                   (uint64_t)bgra->bo_offset + (uint64_t)bgra->pitch * bgra->height <= bgra->len;
   if (ok) {
      if (at == ~0u)
         at = g_twin_next++ % (sizeof(g_twins) / sizeof(g_twins[0]));
      g_twins[at].src = *src;
      g_twins[at].bgra = *bgra;
   }
   pthread_mutex_unlock(&g_lock);
}

void
mfws_onepass_forget(uint32_t bgra_handle)
{
   pthread_mutex_lock(&g_lock);
   if (g_inited)
      unpark_locked();
   if (g_inited && g_batch.active && (g_batch.job.color1_out || g_batch.job.has_copy) &&
       g_batch.twin_bo.handle == bgra_handle)
      flush_locked(); /* its job names the memory that is about to go */
   for (uint32_t i = 0; i < sizeof(g_twins) / sizeof(g_twins[0]); i++)
      if (g_twins[i].bgra.handle == bgra_handle)
         memset(&g_twins[i], 0, sizeof(g_twins[i]));
   pthread_mutex_unlock(&g_lock);
}

/* The BGRA8 tiles in the tile buffer are what the display reads: write them to both surfaces. */
static int
copy_locked(const struct mfws_surface *src, uint32_t bgra_handle, int (*rects)[4], int n)
{
   if (!g_inited || g_dead || !g_batch.active || !g_batch.draws || n <= 0 || n > 96 || !same_surface(&g_batch.dst, src))
      return 0;
   const struct mfws_surface *twin = twin_of(src);
   if (!twin || twin->handle != bgra_handle)
      return 0;
   struct mf_rect touch[96];
   for (int i = 0; i < n; i++)
      touch[i] = (struct mf_rect){ rects[i][0], rects[i][1], rects[i][2], rects[i][3] };
   struct mf_surface copy;
   twin_surface_locked(twin, &copy);
   if (!mf_job_copy(&g_batch.job, &copy, touch, (uint32_t)n))
      return 0;
   g_batch.ops |= 1u << 31;
   return 1;
}

/* 'bgra' gets the tiles around 'rects' from 'src', which holds the whole picture. They only pass through the
 * tile buffer: no shader runs, and the old contents of 'bgra' are not read. */
static int
copy_tiles_locked(const struct mfws_surface *src, const struct mfws_surface *bgra, int (*rects)[4], int n)
{
   if (!g_inited || g_dead || n <= 0 || n > 96 || src->fmt != MFWS_FMT_BGRA8 ||
       bgra->fmt != MFWS_FMT_BGRA8 || src->width != bgra->width || src->height != bgra->height ||
       !src->handle || !bgra->handle || src->handle == bgra->handle || mfws_off("tilecopy"))
      return 0;
   struct mf_rect touch[96];
   for (int i = 0; i < n; i++)
      touch[i] = (struct mf_rect){ rects[i][0], rects[i][1], rects[i][2], rects[i][3] };
   unpark_locked();
   pclear_submit_locked();
   (void)submit_batch_locked(false);
   if (g_dead || g_pclear.active || !begin_locked(src, MF_LOAD_LOAD, NULL))
      return 0;
   struct mf_surface copy;
   twin_surface_locked(bgra, &copy);
   if (!mf_job_copy_only(&g_batch.job, &copy, touch, (uint32_t)n)) {
      g_batch.active = false;
      memset(&g_batch.twin_bo, 0, sizeof(g_batch.twin_bo));
      mf_job_destroy(&g_batch.job);
      return 0;
   }
   g_batch.draws = 1;   /* the batch has work */
   g_batch.ops |= 1u << 31;
   return 1;
}

int
mfws_copy_tiles(const struct mfws_surface *src, const struct mfws_surface *bgra, int (*rects)[4], int n)
{
   pthread_mutex_lock(&g_lock);
   const int r = copy_tiles_locked(src, bgra, rects, n);
   pthread_mutex_unlock(&g_lock);
   return r;
}

static int
onepass_locked(const struct mfws_surface *src, uint32_t bgra_handle, int (*rects)[4], int n)
{
   if (!g_inited || g_dead || !g_batch.active || !g_batch.job.color1_out || g_batch.job.color1_store || n <= 0 || n > 96 ||
       !same_surface(&g_batch.dst, src) || g_batch.twin_bo.handle != bgra_handle || mfws_off("onepass") || g_batch.vb_used + 6 * VERTEX_STRIDE > VB_SIZE ||
       g_batch.param_used + PARAM_STRIDE > PARAM_SIZE || !mf_job_has_room(&g_batch.job, 1024, 4096) ||
       !draw_fits(6 * VERTEX_STRIDE, PARAM_STRIDE))
      return 0;
   const struct mf_render_pipeline *p = get_pipe(KEY_ONEPASS);
   if (!p)
      return 0;
   /* One rectangle over the whole surface: every tile this job renders, for whatever reason, gets the copy. Which
    * tiles that are is decided by the draws before it and by 'rects'. */
   const struct draw_streams streams = draw_streams(6 * VERTEX_STRIDE, PARAM_STRIDE);
   struct mf_bo *vb = streams.vertex;
   float *o = (float *)((uint8_t *)vb->map + g_batch.vb_used);
   memset(o, 0, 6 * VERTEX_STRIDE);
   static const float xy[6][2] = { { -1, 1 }, { 1, 1 }, { -1, -1 }, { 1, 1 }, { 1, -1 }, { -1, -1 } };
   for (int i = 0; i < 6; i++)
      memcpy(o + i * (VERTEX_STRIDE / 4), xy[i], sizeof(xy[i]));
   struct mf_draw md;
   memset(&md, 0, sizeof(md));
   md.pipeline = p;
   md.vb.bo = vb;
   md.vb.stride = VERTEX_STRIDE;
   md.attr_offsets[1] = 8;
   md.attr_offsets[2] = 24;
   md.first_vertex = g_batch.vb_used / VERTEX_STRIDE;
   md.vertex_count = 6;
   md.ubo_bo[1] = streams.params;
   md.ubo_offset[1] = streams.param_offset;
   md.vp_w = (float)src->width;
   md.vp_h = (float)src->height;
   md.has_scissor = true;
   md.sc_x1 = src->width;
   md.sc_y1 = src->height;
   if (!mf_job_draw(&g_batch.job, &md)) {
      go_dead("draw encoding failed");
      g_batch.active = false;
      mf_job_destroy(&g_batch.job);
      return 0;
   }
   struct mf_rect touch[96];
   for (int i = 0; i < n; i++)
      touch[i] = (struct mf_rect){ rects[i][0], rects[i][1], rects[i][2], rects[i][3] };
   mf_job_cover(&g_batch.job, touch, (uint32_t)n, NULL, 0);
   g_batch.job.color1_store = true;
   g_batch.vb_used += 6 * VERTEX_STRIDE;
   g_batch.param_used += PARAM_STRIDE;
   g_batch.draws++;
   g_batch.ops |= 1u << 31;
   g_stats.draws++;
   g_stats.tris += 2;
   return 1;
}

int
mfws_onepass(const struct mfws_surface *src, uint32_t bgra_handle, int (*rects)[4], int n)
{
   pthread_mutex_lock(&g_lock);
   unpark_locked();
   const int r = src->fmt == MFWS_FMT_BGRA8 ? copy_locked(src, bgra_handle, rects, n)
                                             : onepass_locked(src, bgra_handle, rects, n);
   pthread_mutex_unlock(&g_lock);
   return r;
}

int
mfws_clear(uint32_t conn, const struct mfws_surface *dst, const float rgba[4])
{
   if (!mfws_enabled() || !dst || !rgba || !dst->width || !dst->height)
      return 0;
   float c[4];
   for (int i = 0; i < 4; i++)
      c[i] = rgba[i] < 0.0f ? 0.0f : (rgba[i] > 1.0f ? 1.0f : rgba[i]);
   const int dfmt = dst->fmt;
   const bool f16_zero = dfmt == MFWS_FMT_RGBA16F && c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
   const bool all_zero = c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
   if (dfmt == MFWS_FMT_RG16U && !all_zero)
      return 0; /* only zero clears for unsigned integer targets */
   const bool can_hw_clear = dfmt == MFWS_FMT_BGRA8 || dfmt == MFWS_FMT_RGBA8 || f16_zero ||
                             dfmt == MFWS_FMT_RG16U || dfmt == MFWS_FMT_BGR10A2;
   const uint32_t dbpp = dfmt == MFWS_FMT_RGBA16F ? 8u : 4u;
   if (can_hw_clear && dst->handle && dst->va && dst->bpp != 1 && dst->width <= 8192 && dst->height <= 8192 &&
       dst->pitch >= dst->width * dbpp && (dst->bo_offset & 3u) == 0 &&
       (uint64_t)dst->bo_offset + (uint64_t)dst->pitch * dst->height <= dst->len) {
      pthread_mutex_lock(&g_lock);
      if (init_locked(conn)) {
         switch_target_locked(dst, NULL, 0, NULL);
         if (g_batch.active && g_batch.draws > 0)
            submit_batch_locked(false);
         if (!g_dead && !g_batch.active && begin_locked(dst, MF_LOAD_CLEAR, c)) {
            g_stats.draws++;
            g_stats.hw_clears++;
            pthread_mutex_unlock(&g_lock);
            return 1;
         }
         if (!g_dead && g_batch.active && same_surface(&g_batch.dst, dst) && g_batch.draws == 0) {
            g_batch.job.load = MF_LOAD_CLEAR;
            g_batch.job.render_bbox_only = false;
            memcpy(g_batch.job.clear_color, c, sizeof(c));
            g_stats.draws++;
            g_stats.hw_clears++;
            pthread_mutex_unlock(&g_lock);
            return 1;
         }
      }
      pthread_mutex_unlock(&g_lock);
   }
   const float w = (float)dst->width, h = (float)dst->height;
   const struct mfws_vertex v[6] = {
      { 0.0f, 0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { 0.0f, h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { 0.0f, h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
   };
   struct mfws_draw d;
   memset(&d, 0, sizeof(d));
   d.dst = *dst;
   d.op = MFWS_OP_COLOR;
   d.blend = MFWS_BLEND_NONE;
   d.write_mask = 15;
   d.clip_x0 = 0;
   d.clip_y0 = 0;
   d.clip_x1 = (int)dst->width;
   d.clip_y1 = (int)dst->height;
   d.verts = v;
   d.count = 6;
   return mfws_draw(conn, &d);
}

static bool
zero_color(const float c[4])
{
   return c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
}

int
mfws_take_clear(const struct mfws_surface *dst)
{
   if (!g_inited || !dst || !dst->handle)
      return 0;
   bool taken = false;
   pthread_mutex_lock(&g_lock);
   if (g_dead) {
      /* nothing is held */
   } else if (g_pclear.active && same_surface(dst, &g_pclear.dst) && zero_color(g_pclear.color)) {
      g_pclear.active = false;
      taken = true;
   } else if (g_batch.active && g_batch.draws == 0 && g_batch.job.load == MF_LOAD_CLEAR &&
              same_surface(dst, &g_batch.dst) && zero_color(g_batch.job.clear_color)) {
      g_batch.active = false;
      g_big_cache.used_in_batch = false;
      mf_job_destroy(&g_batch.job);
      taken = true;
   }
   pthread_mutex_unlock(&g_lock);
   return taken;
}

int
mfws_submit_async(void)
{
   if (!g_inited)
      return 0;
   pthread_mutex_lock(&g_lock);
   /* Keep g_batch open across endEncoding so consecutive encoders targeting the same surface
    * (e.g. WindowServer's 6-12 back-to-back load=1 passes on the 1920x1080 display surface)
    * fuse into one V3D tile-binning job. Target switches still submit asynchronously inside
    * draw_locked(), and CPU accesses / commit call mfws_flush(). */
   int pending = 0;
   if (!g_dead) {
      if (g_batch.active || g_parked.active) {
         g_stats.fused_encs++;
         pending = 1;
      } else if (g_pclear.active) {
         pending = 1;
      } else {
         for (int i = 0; i < NSUB; i++)
            if (g_slots[i].pending)
               pending = 1;
      }
   }
   pthread_mutex_unlock(&g_lock);
   return pending;
}

/* overlap: hand everything drawn so far to the GPU without waiting. Returns the number of the last job
 * (0: it has to be waited for with mfws_flush). Its slot stays pending, so every later flush still waits for it. */
uint64_t
mfws_submit_nowait(void)
{
   if (!g_inited)
      return 0;
   uint64_t seq = 0;
   pthread_mutex_lock(&g_lock);
   unpark_locked();
   if (!g_dead && has_async_v2() && g_batch.active && !g_pclear.active) {
      submit_batch_locked(false);
      const struct sub_slot *sl = &g_slots[g_last_slot];
      if (!g_dead && !g_pclear.active && sl->pending)
         seq = sl->seqno;
   }
   pthread_mutex_unlock(&g_lock);
   return seq;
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
   if (!g_inited)
      return;
   const uint64_t t0 = mf_perf_now_ns();
   pthread_mutex_lock(&g_lock);
   const bool had_work = flush_locked();
   pthread_mutex_unlock(&g_lock);
   mf_perf_record_flush((uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)),
                        mf_perf_now_ns() - t0, had_work);
}

static void
submit_open_locked(void)
{
   if (!has_async_v2()) {
      flush_locked();
   } else {
      pclear_submit_locked();
      g_pclear_submitting = true;   /* a clear that is still open goes out too */
      submit_batch_locked(false);
      g_pclear_submitting = false;
   }
}

static void
submit_locked(void)
{
   unpark_locked();
   submit_open_locked();
}

void
mfws_submit(void)
{
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   submit_locked();
   pthread_mutex_unlock(&g_lock);
}

void
mfws_submit_others(const struct mfws_surface *dst)
{
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   unpark_locked();
   if (g_pclear.active || !g_batch.active || !same_surface(&g_batch.dst, dst))
      submit_locked();
   pthread_mutex_unlock(&g_lock);
}

void
mfws_submit_before(struct mfws_ref dst, uint64_t pixels, const struct mfws_ref *reads, unsigned n)
{
   if (!g_inited)
      return;
   pthread_mutex_lock(&g_lock);
   if (g_parked.active ? batch_lets_pass(&g_parked, dst, reads, n, NULL) : park_locked(dst, pixels, reads, n, NULL))
      submit_open_locked();
   else
      submit_locked();
   pthread_mutex_unlock(&g_lock);
}

static int
call_locked(const struct mfws_surface *dst, struct mf_job *part, uint64_t *receipt)
{
   if (!g_inited || g_dead)
      return 0;
   unpark_locked();
   if (g_pclear.active || !g_batch.active || !same_surface(&g_batch.dst, dst) || g_batch.nparts == MAX_PARTS ||
       !mf_job_call(&g_batch.job, part)) {
      submit_locked();
      if (g_dead || !begin_locked(dst, MF_LOAD_LOAD, NULL))
         return 0;
      if (!mf_job_call(&g_batch.job, part)) {
         g_batch.active = false;
         mf_job_destroy(&g_batch.job);
         return 0;
      }
   }
   g_batch.receipts[g_batch.nparts++] = receipt;
   g_batch.draws += part->draw_count;
   g_batch.ops |= 1u << 30;
   return 1;
}

int
mfws_call(const struct mfws_surface *dst, struct mf_job *part, uint64_t *receipt)
{
   pthread_mutex_lock(&g_lock);
   const int r = call_locked(dst, part, receipt);
   pthread_mutex_unlock(&g_lock);
   return r;
}

/* Switch word in pectin_off: "clearkeep" makes this an ordinary mfws_flush again. */
void
mfws_flush_for(const uint32_t *handles, unsigned n)
{
   if (!g_inited)
      return;
   if (mfws_off("clearkeep")) {
      mfws_flush();
      return;
   }
   const uint64_t t0 = mf_perf_now_ns();
   pthread_mutex_lock(&g_lock);
   unpark_locked();
   bool had_work = submit_batch_locked(false); /* a batch that only clears becomes the held clear */
   bool hit = false;
   for (unsigned i = 0; i < n && g_pclear.active; i++)
      hit = hit || handles[i] == g_pclear.dst.handle;
   if (hit) {
      pclear_submit_locked();
      had_work = true;
   }
   for (int k = 0; k < NSUB; k++)
      had_work = had_work || g_slots[k].pending;
   wait_all_locked();
   pthread_mutex_unlock(&g_lock);
   mf_perf_record_flush((uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)),
                        mf_perf_now_ns() - t0, had_work);
}

const char *
mfws_stats(void)
{
   static char buf[256];
   snprintf(buf, sizeof(buf), "mfws %s: %llu GPU draws (%llu tris, %llu hwclr) in %llu jobs (%llu fused), "
            "%llu declined, %llu failures, submit %llu us (sub %llu + wait %llu)",
            g_dead ? "OFF" : "on", (unsigned long long)g_stats.draws, (unsigned long long)g_stats.tris,
            (unsigned long long)g_stats.hw_clears, (unsigned long long)g_stats.batches,
            (unsigned long long)g_stats.fused_encs, (unsigned long long)g_stats.declined,
            (unsigned long long)g_stats.failures, (unsigned long long)g_stats.submit_us,
            (unsigned long long)g_stats.sub_us, (unsigned long long)g_stats.wait_us);
   return buf;
}
