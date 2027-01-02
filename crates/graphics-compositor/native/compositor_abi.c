/* Native storage and platform calls for the Rust compositor. Adapted from
 * graphics/compositor/mfws.c at b2f5a42. All pointers in pectin_ws_context
 * are stationary. */
#include "mfws.h"
#include "batch.h"
#include "params.h"
#include "pool.h"
#include "render.h"
#include "runtime.h"
#include "scanout.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "mfv3d.h"
#include "mfv3d_iokit.h"

#include "compiler/nir/nir.h"
#include "compiler/nir/nir_builder.h"

/* The Rust shaders use Mesa's LP64 builder, typed SSA definitions and
 * generated opcode numbers. Check layouts against this build's headers. */
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 &&
               offsetof(nir_builder, shader) == 24 && offsetof(nir_builder, impl) == 32, "shader builder");
_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 &&
               offsetof(nir_def, num_components) == 20 && sizeof(((nir_def *)0)->num_components) == 1 &&
               offsetof(nir_def, bit_size) == 21 && sizeof(((nir_def *)0)->bit_size) == 1, "SSA definition");
_Static_assert(sizeof(nir_component_mask_t) == 2 && sizeof(nir_op) == 4, "color lane mask and opcode");
_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_FRAGMENT == 4, "compositor stages");
_Static_assert(VERT_ATTRIB_GENERIC0 == 15 && VERT_ATTRIB_GENERIC1 == 16 && VERT_ATTRIB_GENERIC2 == 17 &&
               VARYING_SLOT_POS == 0 && VARYING_SLOT_VAR0 == 32 && VARYING_SLOT_VAR1 == 33 &&
               FRAG_RESULT_DATA0 == 4 && FRAG_RESULT_DATA1 == 5 && INTERP_MODE_SMOOTH == 1 &&
               nir_var_shader_in == 4 && nir_var_shader_out == 8, "compositor bindings");

typedef struct _nir_load_ubo_indices color_ubo_indices;
typedef struct _nir_load_tlb_color_brcm_indices color_tlb_indices;
_Static_assert(sizeof(color_ubo_indices) == 24 && _Alignof(color_ubo_indices) == 4 &&
               offsetof(color_ubo_indices, _) == 0 && offsetof(color_ubo_indices, access) == 4 &&
               offsetof(color_ubo_indices, align_mul) == 8 && offsetof(color_ubo_indices, align_offset) == 12 &&
               offsetof(color_ubo_indices, range_base) == 16 && offsetof(color_ubo_indices, range) == 20,
               "UBO indices");
_Static_assert(sizeof(color_tlb_indices) == 12 && _Alignof(color_tlb_indices) == 4 &&
               offsetof(color_tlb_indices, _) == 0 && offsetof(color_tlb_indices, base) == 4 &&
               offsetof(color_tlb_indices, component) == 8, "tile buffer indices");
_Static_assert(sizeof(nir_tex_src) == 40 && _Alignof(nir_tex_src) == 8 && sizeof(nir_tex_src_type) == 4 &&
               nir_tex_src_coord == 0 && nir_tex_src_lod == 5, "texture sources");
_Static_assert(sizeof(nir_tex_instr) == 136 && _Alignof(nir_tex_instr) == 8 &&
               offsetof(nir_tex_instr, instr) == 0 && offsetof(nir_tex_instr, def) == 32 &&
               offsetof(nir_tex_instr, sampler_dim) == 56 && sizeof(enum glsl_sampler_dim) == 4 &&
               offsetof(nir_tex_instr, dest_type) == 60 && sizeof(nir_alu_type) == 1 &&
               offsetof(nir_tex_instr, op) == 64 && sizeof(nir_texop) == 4 &&
               offsetof(nir_tex_instr, src) == 72 && offsetof(nir_tex_instr, coord_components) == 84 &&
               nir_texop_txl == 2 && GLSL_SAMPLER_DIM_2D == 1 && nir_type_float32 == 160, "texture");

_Static_assert(MFWS_CPROG_OPS == 6, "color program length");
_Static_assert(MFWS_TF_LUMC == 1 && MFWS_TF_CM3 == 2 && MFWS_TF_SDRN == 3 && MFWS_TF_MIX == 4 &&
               MFWS_TF_GAIN == 5 && MFWS_TF_CM3NB == 7 && MFWS_TF_CM4 == 8, "texture functions");

_Static_assert(sizeof(struct tex_params) == 32 && offsetof(struct tex_params, w) == 16, "texture parameters");
_Static_assert(sizeof(struct level_params) == 16, "mip parameters");
_Static_assert(sizeof(((struct draw_params *)0)->st[0]) == 48 && POFF(tex) == 0, "stage parameters");
_Static_assert(MFWS_IN_TEX == 0 && MFWS_IN_XRG == 1 && MFWS_IN_AAAA == 2 && MFWS_IN_RRRR == 3 &&
               MFWS_IN_RRRG == 4 && MFWS_IN_BLK == 5 && MFWS_IN_WHT == 6 && MFWS_IN_ZERO == 7 &&
               MFWS_IN_CIR == 8 && MFWS_IN_SQR == 9 && MFWS_IN_DST == 10 && MFWS_IN_RRG == 11 &&
               MFWS_IN_RSD == 12 && MFWS_IN_GGGG == 13 && MFWS_IN_BBBB == 14 && MFWS_IN_INV == 15 &&
               MFWS_IN_AAA1 == 16 && MFWS_IN_RRR1 == 17 && MFWS_IN_REF == 18 && MFWS_IN_DFR == 19 &&
               MFWS_IN_DFA == 20 && MFWS_IN_SXR == 21 && MFWS_IN_SAR == 22 && MFWS_IN_ARA == 23 &&
               MFWS_IN_ARX == 24 && MFWS_IN_COUNT == 25, "fragment inputs");
_Static_assert(MFWS_OP_COLOR == 0 && MFWS_OP_IMG == 1 && MFWS_OP_MUA == 2 && MFWS_OP_M1A == 3 &&
               MFWS_OP_SHADOW == 4 && MFWS_OP_PNC == 5 && MFWS_OP_BDS == 6 && MFWS_OP_BVC == 8 &&
               MFWS_OP_VCM == 9 && MFWS_OP_LRP == 10 && MFWS_OP_ADD == 11 && MFWS_OP_SPL == 12 &&
               MFWS_OP_S1A == 13 && MFWS_OP_SDF_OUT == 16 && MFWS_OP_SDF_RIM == 17 && MFWS_OP_SDF_DKF == 18,
               "fragment operations");
_Static_assert(MFWS_OP_GLASS == 7 && MFWS_OP_BLUR == 14 && MFWS_OP_VBLUR == 15 && MFWS_OP_COPY_CLAMP == 19 &&
               MFWS_OP_GLASS_TEX == 20 && MFWS_OP_CS_CAP_DS == 21 && MFWS_OP_CS_BLUR == 22 &&
               MFWS_OP_HDR_BACKDROP_QUARTER == 23 && MFWS_OP_COUNT == 24, "fragment effects");

#define ALU(name) const uint32_t pectin_color_op_##name = nir_op_##name
ALU(fabs);
ALU(fneg);
ALU(fsat);
ALU(frcp);
ALU(fsqrt);
ALU(flog2);
ALU(fexp2);
ALU(pack_half_2x16);
ALU(unpack_half_2x16);
ALU(f2i32);
ALU(i2f32);
ALU(u2f32);
ALU(ffloor);
ALU(unpack_unorm_4x8);
ALU(f2u32);
ALU(b2i32);
ALU(fpow);
ALU(fmin);
ALU(fmax);
ALU(fmul);
ALU(fdiv);
ALU(fadd);
ALU(fsub);
ALU(fdot3);
ALU(flt);
ALU(iand);
ALU(pack_half_2x16_split);
ALU(vec2);
ALU(fdot4);
ALU(iadd);
ALU(isub);
ALU(imul);
ALU(imin);
ALU(imax);
ALU(umin);
ALU(ushr);
ALU(ult);
ALU(ige);
ALU(ior);
ALU(fge);
ALU(fneu);
ALU(ilt);
ALU(umax);
ALU(ishl);
ALU(ieq);
const uint32_t pectin_color_op_bit_and = nir_op_iand;
const uint32_t pectin_color_op_bit_or = nir_op_ior;
ALU(vec3);
ALU(flrp);
ALU(bcsel);
ALU(vec4);
#undef ALU

/* The generated and inline-only Mesa functions have no library symbol.
 * Expose their addresses with the signatures used in color_nir. */
#define EMIT(name, fn, ...) nir_def *(*const pectin_color_inline_##name)(nir_builder *, __VA_ARGS__) = fn
EMIT(imm_float, nir_imm_float, float);
EMIT(imm_vec3, nir_imm_vec3, float, float, float);
EMIT(fadd_imm, nir_fadd_imm, nir_def *, double);
EMIT(fmul_imm, nir_fmul_imm, nir_def *, double);
EMIT(flt_imm, nir_flt_imm, nir_def *, double);
EMIT(fgt_imm, nir_fgt_imm, nir_def *, double);
EMIT(fge_imm, nir_fge_imm, nir_def *, double);
EMIT(feq_imm, nir_feq_imm, nir_def *, double);
EMIT(ieq_imm, nir_ieq_imm, nir_def *, uint64_t);
EMIT(ine_imm, nir_ine_imm, nir_def *, uint64_t);
EMIT(imm_int, nir_imm_int, int);
EMIT(imm_vec4, nir_imm_vec4, float, float, float, float);
EMIT(iadd_bits, nir_iadd_imm, nir_def *, uint64_t);
EMIT(iand_imm, nir_iand_imm, nir_def *, uint64_t);
EMIT(ishl_imm, nir_ishl_imm, nir_def *, unsigned);
EMIT(ushr_imm, nir_ushr_imm, nir_def *, unsigned);
EMIT(ilt_imm, nir_ilt_imm, nir_def *, uint64_t);
EMIT(ddx, nir_ddx, nir_def *);
EMIT(ddy, nir_ddy, nir_def *);
EMIT(imm_bool, nir_imm_bool, bool);
EMIT(ior_imm, nir_ior_imm, nir_def *, uint64_t);
EMIT(f2f16_rtne, nir_f2f16_rtne, nir_def *);
EMIT(f2f32, nir_f2f32, nir_def *);
EMIT(ige_imm, nir_ige_imm, nir_def *, uint64_t);
EMIT(load, nir_load_var, nir_variable *);
EMIT(channel, nir_channel, nir_def *, unsigned);
EMIT(channels, nir_channels, nir_def *, nir_component_mask_t);
EMIT(ubo, _nir_build_load_ubo, unsigned, unsigned, nir_def *, nir_def *, color_ubo_indices);
EMIT(tlb, _nir_build_load_tlb_color_brcm, unsigned, unsigned, nir_def *, color_tlb_indices);
#undef EMIT
nir_tex_src (*const pectin_color_source)(nir_tex_src_type, nir_def *) = nir_tex_src_for_ssa;
nir_intrinsic_instr *(*const pectin_color_demote_if)(nir_builder *, nir_def *) = nir_demote_if;
void (*const pectin_color_break_if)(nir_builder *, nir_def *) = nir_break_if;
void (*const pectin_color_store)(nir_builder *, nir_variable *, nir_def *, unsigned) = nir_store_var;

/* Mesa packs variable metadata in bitfields. */
void
pectin_color_location(nir_variable *v, unsigned location, bool smooth)
{
   v->data.location = location;
   if (smooth)
      v->data.interpolation = INTERP_MODE_SMOOTH;
}

unsigned
pectin_color_storage(const nir_variable *v, unsigned *mode)
{
   *mode = v->data.mode;
   return glsl_get_vector_elements(v->type);
}

#ifdef PECTIN_COLOR_NIR_TEST
/* The stand-alone shader comparison links Mesa without the platform backend. */
#include "util/blob.h"

/* Keep the texture sources and tile-buffer intrinsic independent of the
 * production adapter, as in mfws.c at 2bcf1b8. */
nir_def *
pectin_reference_txl(nir_builder *b, nir_def *xy)
{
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
pectin_reference_tlb(nir_builder *b, unsigned target, unsigned component)
{
   if (target > 1 || component > 3)
      abort();
   return nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, target), .base = 0, .component = component);
}

nir_def *(*const pectin_color_undef)(nir_builder *, unsigned, unsigned) = nir_undef;
void (*const pectin_color_validate)(nir_shader *, const char *) = nir_validate_shader;
void (*const pectin_color_finish)(struct blob *) = blob_finish;

#else

static struct mf_device g_dev;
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

static const struct pectin_session g_session = {
   .lock = &g_lock, .recovery = &g_recovery,
};

static const struct pectin_setup g_setup = {
   .device = &g_dev, .client = &g_kio, .initialized = &g_inited, .slots = &g_queue.slots,
   .log = &g_log, .streams = &g_streams,
};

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
};

/* ---- batches ---------------------------------------------------------------- */

static const struct pectin_wait_ops g_wait = {
   .queue = &g_queue, .parts = &g_batch.record.parts,
   .order = &g_order, .drawn = g_drawn, .recovery = &g_recovery,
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
   .switches = &g_switches, .switch_file = PECTIN_GRAPHICS_DIAGNOSTICS ? "/private/tmp/pectin_off" : NULL,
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

static const struct pectin_draw_job g_draw_job = {
   .job = &g_batch.job, .buffers = g_batch.job.bos, .count = &g_batch.job.bo_count,
   .foreign = &g_batch.foreign.count, .second_store = &g_batch.job.color1_store, .copy = &g_batch.job.has_copy,
   .streams = &g_streams,
};

static const struct pectin_blur_ops g_blur = {
   .device = &g_dev,
   .streams = &g_streams,
};

static struct mf_rect g_touch[512], g_full[256]; /* under g_lock */

static const struct pectin_render_ops g_render = {
   .textures = &g_textures, .job = &g_draw_job,
   .blur = &g_blur,
   .pipelines = &g_pipelines, .touch = &g_touch, .full = &g_full,
};

static const struct pectin_draw_ops g_draw = {
   .setup = &g_setup, .render = &g_render, .session = &g_session,
};

static const struct pectin_scanout_ops g_scanout = {
   .order = &g_order, .displays = &g_twins, .job = &g_draw_job,
   .pipelines = &g_pipelines, .twin = &g_batch.twin_bo, .second = &g_batch.job.color1_out,
};

const struct pectin_context pectin_ws_context = {
   .draw = &g_draw, .pool = &g_pool, .scanout = &g_scanout,
};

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

#endif /* PECTIN_COLOR_NIR_TEST */
