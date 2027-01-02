/* Mesa inline interfaces and platform operations for the Rust compositor.
 * Adapted from graphics/compositor/mfws.c at b2f5a42. */
/* The standalone stream checks the SDK without linking Mesa. */
#include "stream.h"
#include <pthread.h>
#include <stddef.h>
#include <time.h>
#ifdef __APPLE__
#include <dispatch/dispatch.h>
#include <mach/mach.h>
#include <os/lock.h>
#else
#include <errno.h>
#include <semaphore.h>
#endif

_Static_assert(sizeof(struct mf_stream_op) == 16 && _Alignof(struct mf_stream_op) == 8, "stream header");
_Static_assert(offsetof(struct mf_stream_op, bytes) == 0 && offsetof(struct mf_stream_op, kind) == 4, "stream fields");
_Static_assert(offsetof(struct mf_stream_op, object) == 8 && offsetof(struct mf_stream_op, data) == 16, "stream payload");

_Static_assert(sizeof(pthread_mutex_t) <= 64 && _Alignof(pthread_mutex_t) == 8, "stream mutex");
_Static_assert(sizeof(pthread_cond_t) == 48 && _Alignof(pthread_cond_t) == 8, "stream condition");
_Static_assert(sizeof(pthread_t) == 8 && _Alignof(pthread_t) == 8, "pthread handle");
_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8, "pthread attributes");
#ifdef __APPLE__
_Static_assert(sizeof(os_unfair_lock) == 4 && _Alignof(os_unfair_lock) == 4 &&
               ((os_unfair_lock)OS_UNFAIR_LOCK_INIT)._os_unfair_lock_opaque == 0, "stream and damage locks");
_Static_assert(sizeof(pthread_mutex_t) == 64 && offsetof(pthread_mutex_t, __sig) == 0 &&
               offsetof(pthread_mutex_t, __opaque) == 8 &&
               ((pthread_mutex_t)PTHREAD_MUTEX_INITIALIZER).__sig == 0x32aaaba7 &&
               ((pthread_mutex_t)PTHREAD_MUTEX_INITIALIZER).__opaque[0] == 0, "Darwin mutex initializer");
_Static_assert(offsetof(pthread_cond_t, __sig) == 0 && offsetof(pthread_cond_t, __opaque) == 8 &&
               ((pthread_cond_t)PTHREAD_COND_INITIALIZER).__sig == 0x3cb0b1bb &&
               ((pthread_cond_t)PTHREAD_COND_INITIALIZER).__opaque[0] == 0, "Darwin condition initializer");
_Static_assert(sizeof(dispatch_once_t) == 8 && _Alignof(dispatch_once_t) == 8, "dispatch predicate");
_Static_assert(sizeof(dispatch_semaphore_t) == 8, "dispatch semaphore");
_Static_assert(sizeof(integer_t) == 4 && sizeof(mach_port_t) == 4, "Mach policy fields");
_Static_assert(PTHREAD_CREATE_DETACHED == 2, "Darwin detached thread");
_Static_assert(CLOCK_UPTIME_RAW == 8 && DISPATCH_TIME_FOREVER == UINT64_MAX, "stream wait");
_Static_assert(sizeof(natural_t) == 4 && sizeof(mach_msg_type_number_t) == 4, "Mach counts");
_Static_assert(THREAD_BASIC_INFO == 3 && THREAD_BASIC_INFO_COUNT == 10, "thread basic info");
_Static_assert(offsetof(thread_basic_info_data_t, policy) == 5 * sizeof(integer_t), "policy");
_Static_assert(POLICY_RR == 2 && THREAD_SCHED_RR_INFO == 11 && POLICY_RR_INFO_COUNT == 5, "round robin");
_Static_assert(offsetof(policy_rr_info_data_t, base_priority) == sizeof(integer_t), "base priority");
_Static_assert(THREAD_EXTENDED_POLICY == 1 && THREAD_EXTENDED_POLICY_COUNT == 1, "extended policy");
_Static_assert(offsetof(thread_extended_policy_data_t, timeshare) == 0, "timesharing");
_Static_assert(THREAD_PRECEDENCE_POLICY == 3 && THREAD_PRECEDENCE_POLICY_COUNT == 1, "precedence policy");
_Static_assert(offsetof(thread_precedence_policy_data_t, importance) == 0, "importance");
#else
_Static_assert(sizeof(sem_t) == 32 && _Alignof(sem_t) == 8, "Linux wake semaphore");
_Static_assert(PTHREAD_MUTEX_DEFAULT == 0, "Linux default mutex");
_Static_assert(PTHREAD_CREATE_DETACHED == 1, "Linux detached thread");
_Static_assert(CLOCK_MONOTONIC == 1 && EINTR == 4, "Linux stream wait");
_Static_assert(sizeof(struct timespec) == 16 && _Alignof(struct timespec) == 8, "Linux clock");
_Static_assert(offsetof(struct timespec, tv_sec) == 0 && offsetof(struct timespec, tv_nsec) == 8 &&
               sizeof(time_t) == 8 && sizeof(long) == 8, "Linux timespec fields");
#endif

#ifndef PECTIN_STREAM_LAYOUT_ONLY
#include "drawing.h"
#include "params.h"

#include <stdbool.h>
#include <stdlib.h>
#include <string.h>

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

#ifdef PECTIN_COLOR_NIR_TEST
/* The stand-alone shader comparison links Mesa without the platform backend. */
#include "util/blob.h"

nir_def *(*const pectin_color_undef)(nir_builder *, unsigned, unsigned) = nir_undef;
void (*const pectin_color_validate)(nir_shader *, const char *) = nir_validate_shader;
void (*const pectin_color_finish)(struct blob *) = blob_finish;

#else

const bool pectin_ws_diagnostics = PECTIN_GRAPHICS_DIAGNOSTICS;

/* Rust mixes initialized picture fields directly. Uploaded texels, unused
 * vertex attributes and reserved program tails may be unwritten. Keep the
 * native byte operation here for those mappings. */
uint64_t
pectin_mapped_hash(uint64_t h, const void *data, size_t n)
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

/* The native caller address belongs to the Metal call site. */
void pectin_flush(uintptr_t caller);
bool pectin_try_flush_for(uintptr_t caller, const uint32_t *handles, uint32_t count, bool diagnostics);

void
mfws_flush(void)
{
   pectin_flush((uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0)));
}

/* Switch word in pectin_off: "clearkeep" makes this an ordinary mfws_flush again. */
void
mfws_flush_for(const uint32_t *handles, unsigned n)
{
   const uintptr_t caller = (uintptr_t)__builtin_extract_return_addr(__builtin_return_address(0));
   if (!pectin_try_flush_for(caller, handles, n, PECTIN_GRAPHICS_DIAGNOSTICS))
      mfws_flush();
}

#endif /* PECTIN_COLOR_NIR_TEST */
#endif /* !PECTIN_STREAM_LAYOUT_ONLY */
