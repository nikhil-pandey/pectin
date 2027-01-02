/* Mesa inline interfaces and platform operations for the Rust compositor.
 * Adapted from graphics/compositor/mfws.c at b2f5a42. */
#include "drawing.h"
#include "params.h"

#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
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

pthread_mutex_t pectin_compositor_lock = PTHREAD_MUTEX_INITIALIZER;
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
