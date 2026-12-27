/* Original vertex shader from graphics/compositor/mfws.c at 63519a1. */
/* VS: attr0 = NDC xy, attr1 = (u0 v0 u1 v1), attr2 = colour. */
static nir_shader *
reference_build_vs(void)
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

/* Complete fragment shader from graphics/compositor/mfws.c and
 * mfws_hdr_backdrop.inc at ef59039. Use the original C color, texture and
 * stage builders for the comparisons, including the final shader blend. */
#define KEY_XR10(k) ((unsigned)(((k) >> 26) & 1u))
#define KEY_XR2P(k) ((unsigned)(((k) >> 41) & 1u))
#define KEY_OP(k) ((unsigned)((k) & 31u))
#define KEY_IN(k, s) ((unsigned)(((k) >> ((s) ? 10 : 5)) & 31u))
#define KEY_FMT(k, s) ((unsigned)(((k) >> ((s) ? 20 : 15)) & 15u))
#define KEY_LIN(k, s) ((unsigned)(((k) >> ((s) ? 24 : 19)) & 1u))
#define KEY_SB(k) ((unsigned)(((k) >> 27) & 15u))
#define KEY_TF(k) ((unsigned)(((k) >> 31) & 15u))
#define KEY_EXTRA(k) ((unsigned)(((k) >> 35) & 31u))
#define KEY_F16(k) ((unsigned)(((k) >> 40) & 1u))
#define KEY_XR1P(k) ((unsigned)(((k) >> 42) & 1u))
/* unbounded-range RGBA16F target (QuartzCore "Xhfcu"): no [0, 1] clamp of the destination read / output */
#define KEY_UNB(k) ((unsigned)(((k) >> 44) & 1u))
#define KEY_BLUR_TMU(k) ((unsigned)(((k) >> 46) & 1u))
/* bits 47-51, 52-56: colour program of texture 0, 1 (index + 1 into g_cprogs); 57, 58: saturate after it */
#define KEY_CCLAMP(k, s) ((unsigned)(((k) >> ((s) ? 58 : 57)) & 1u))
/* bit 59: "videofilter" off, or a picture too small for it: every texel of a 2-plane film fetches its own chroma */
#define KEY_YCC_TEXELS(k) ((unsigned)(((k) >> 59) & 1u))
/* bits 61, 62: texture 0, 1 also reads its next mip level */
#define KEY_NEXT(k, s) ((unsigned)(((k) >> ((s) ? 62 : 61)) & 1u))
static bool g_ycc_texels; /* KEY_YCC_TEXELS of the shader being built (build_fs, under g_lock) */
static bool g_next[2];    /* KEY_NEXT of it */

/* (uint)(sat(v) * 255 + 0.5) */
static nir_def *
to_u8(nir_builder *b, nir_def *v)
{
   return nir_f2u32(b, nir_fadd_imm(b, nir_fmul_imm(b, nir_fsat(b, v), 255.0), 0.5));
}

static nir_def *
q8(nir_builder *b, nir_def *v)
{
   return nir_fmul_imm(b, nir_u2f32(b, to_u8(b, v)), 1.0 / 255.0);
}

static nir_def *
splat(nir_builder *b, nir_def *v)
{
   return nir_vec4(b, v, v, v, v);
}

static nir_def *
with_alpha(nir_builder *b, nir_def *rgb, nir_def *a)
{
   return nir_vec4(b, nir_channel(b, rgb, 0), nir_channel(b, rgb, 1), nir_channel(b, rgb, 2), a);
}

static bool
key_reads_dst(uint64_t key)
{
   const unsigned op = KEY_OP(key);
   if (KEY_XR10(key) || KEY_SB(key) != SB_HW || op == MFWS_OP_BDS || op == MFWS_OP_VCM)
      return true;
   const bool st1 = op == MFWS_OP_MUA || op == MFWS_OP_M1A || op == MFWS_OP_PNC || op == MFWS_OP_BDS ||
                    op == MFWS_OP_BVC || op == MFWS_OP_LRP || op == MFWS_OP_ADD ||
                    (op == MFWS_OP_IMG && KEY_TF(key) == MFWS_TF_MIX);
   const bool st0 = op != MFWS_OP_COLOR && op != MFWS_OP_GLASS && op != MFWS_OP_BLUR && op != MFWS_OP_VBLUR &&
                    !(op == MFWS_OP_IMG && KEY_TF(key) == MFWS_TF_CMA);
   return (st0 && KEY_IN(key, 0) == MFWS_IN_DST) || (st1 && KEY_IN(key, 1) == MFWS_IN_DST);
}

#define color_program reference_color_program
#define fetch reference_fetch
#define fetch_zero reference_fetch_zero
#define cs_bilinear reference_cs_bilinear
#define sample reference_sample
#define blur_sample reference_blur_sample
#define tlb_dst reference_tlb_dst
#define vblur_box reference_vblur_box
#include "color_reference.inc"
#include "texture_reference.inc"
#include "fragment_reference.inc"

static nir_def *
half_round_away_at_ties(nir_builder *b, nir_def *value)
{
   nir_def *exp = nir_iand_imm(b, nir_ushr_imm(b, value, 23), 255);
   nir_def *bounded = nir_umin(b, nir_umax(b, exp, nir_imm_int(b, 102)), nir_imm_int(b, 113));
   nir_def *midpoint = nir_ishl(b, nir_imm_int(b, 1), nir_isub(b, nir_imm_int(b, 125), bounded));
   nir_def *significand = nir_ior_imm(b, nir_iand_imm(b, value, 0x7fffff), 0x800000);
   nir_def *discard = nir_iand(b, significand, nir_iadd_imm(b, nir_ishl_imm(b, midpoint, 1), -1));
   nir_def *inside = nir_ult(b, nir_iadd_imm(b, exp, -102), nir_imm_int(b, 41));
   nir_def *bump = nir_iand(b, inside, nir_ieq(b, midpoint, discard));
   return nir_f2f32(b, nir_f2f16_rtne(b, nir_iadd(b, value, nir_b2i32(b, bump))));
}

/* At the measured half-texel coordinates, QuartzCore's sampler truncates
 * the four values to 17 fractional bits at their shared maximum exponent. */
static nir_def *
hdr_backdrop_half_texel(nir_builder *b, nir_def *x, nir_def *y, nir_def *w, nir_def *h, nir_def *pitch)
{
   const unsigned fmt = MFWS_FMT_RGBA16F_RAW;
   nir_def *lx = nir_iadd_imm(b, x, -1), *ly = nir_iadd_imm(b, y, -1);
   nir_def *a = fetch(b, 0, fmt, lx, ly, w, h, pitch);
   nir_def *c = fetch(b, 0, fmt, x, ly, w, h, pitch);
   nir_def *d = fetch(b, 0, fmt, lx, y, w, h, pitch);
   nir_def *e = fetch(b, 0, fmt, x, y, w, h, pitch);
   nir_def *max_bits = nir_umax(b, nir_umax(b, nir_iand_imm(b, a, 0x7fffffff), nir_iand_imm(b, c, 0x7fffffff)),
                               nir_umax(b, nir_iand_imm(b, d, 0x7fffffff), nir_iand_imm(b, e, 0x7fffffff)));
   nir_def *source_finite = nir_ult(b, max_bits, nir_imm_int(b, 0x7f800000));
   nir_def *exp = nir_umin(b, nir_umax(b, nir_ushr_imm(b, max_bits, 23), nir_imm_int(b, 103)), nir_imm_int(b, 142));
   nir_def *scale = nir_ishl_imm(b, nir_isub(b, nir_imm_int(b, 271), exp), 23);
   /* Nonfinite lanes don't use integer alignment. An IEEE sum gives the
    * observed infinity or NaN, and avoids f2i of an infinite input. */
   nir_def *special = nir_fadd(b, nir_fadd(b, a, c), nir_fadd(b, d, e));
   nir_def *zero = nir_imm_float(b, 0.0);
   a = nir_bcsel(b, source_finite, a, zero);
   c = nir_bcsel(b, source_finite, c, zero);
   d = nir_bcsel(b, source_finite, d, zero);
   e = nir_bcsel(b, source_finite, e, zero);
   nir_def *a_fixed = nir_f2i32(b, nir_fmul(b, a, scale));
   nir_def *c_fixed = nir_f2i32(b, nir_fmul(b, c, scale));
   nir_def *d_fixed = nir_f2i32(b, nir_fmul(b, d, scale));
   nir_def *e_fixed = nir_f2i32(b, nir_fmul(b, e, scale));
   nir_def *sum = nir_iadd(b, nir_iadd(b, a_fixed, c_fixed), nir_iadd(b, d_fixed, e_fixed));
   nir_def *unscale = nir_ishl_imm(b, nir_iadd_imm(b, exp, -19), 23);
   nir_def *interpolated = half_round_away_at_ties(b, nir_fmul(b, nir_i2f32(b, sum), unscale));
   return nir_bcsel(b, source_finite, interpolated, special);
}

static nir_def *
hdr_backdrop_quarter(nir_builder *b, nir_def *uv)
{
   nir_def *pi = ubo_load(b, 4, 1, nir_imm_int(b, 16));
   nir_def *w = nir_channel(b, pi, 0), *h = nir_channel(b, pi, 1), *pitch = nir_channel(b, pi, 2);
   nir_def *x = nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_channel(b, uv, 0), 0.5)));
   nir_def *y = nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_channel(b, uv, 1), 0.5)));
   nir_variable *index = nir_local_variable_create(b->impl, glsl_int_type(), "hdr_backdrop_tap");
   nir_variable *acc = nir_local_variable_create(b->impl, glsl_vec4_type(), "hdr_backdrop_sum");
   nir_store_var(b, index, nir_imm_int(b, 0), 1);
   nir_store_var(b, acc, nir_imm_vec4(b, 0, 0, 0, 0), 15);
   nir_loop *loop = nir_push_loop(b);
   nir_def *k = nir_load_var(b, index);
   nir_break_if(b, nir_ige_imm(b, k, 4));
   nir_def *sx = nir_iadd(b, x, nir_bcsel(b, nir_ieq_imm(b, nir_iand_imm(b, k, 1), 0),
                                         nir_imm_int(b, -1), nir_imm_int(b, 1)));
   nir_def *sy = nir_iadd(b, y, nir_bcsel(b, nir_ieq_imm(b, nir_iand_imm(b, k, 2), 0),
                                         nir_imm_int(b, 1), nir_imm_int(b, -1)));
   nir_def *sample = hdr_backdrop_half_texel(b, sx, sy, w, h, pitch);
   /* Quarter weighting preserves exact finite-half rounding when the
    * f32 sum with the half accumulator is narrowed after each tap. */
   nir_def *sum = nir_fadd(b, nir_load_var(b, acc), nir_fmul_imm(b, sample, 0.25));
   nir_store_var(b, acc, nir_f2f32(b, nir_f2f16_rtne(b, sum)), 15);
   nir_store_var(b, index, nir_iadd_imm(b, k, 1), 1);
   nir_pop_loop(b, loop);
   nir_def *out = nir_load_var(b, acc);
   nir_def *nan = nir_ult(b, nir_imm_int(b, 0x7f800000), nir_iand_imm(b, out, 0x7fffffff));
   return nir_bcsel(b, nan, nir_imm_int(b, 0x7fc00000), out);
}

static nir_shader *
reference_build_fs(uint64_t key)
{
   nir_builder b = nir_builder_init_simple_shader(MESA_SHADER_FRAGMENT, mf_nir_options(&g_dev), "mfws_fs");
   if (key == KEY_ONEPASS) {
      /* RT0 as it is in the tile buffer, to RT1: the same 16-bit floats a copy job reads from memory */
      nir_variable *c = nir_variable_create(b.shader, nir_var_shader_out, glsl_vec4_type(), "copy");
      c->data.location = FRAG_RESULT_DATA1;
      nir_store_var(&b, c, tlb_dst(&b, false, true, false, false, true), 0xf);
      return b.shader;
   }
   g_ycc_texels = KEY_YCC_TEXELS(key);
   g_next[0] = KEY_NEXT(key, 0);
   g_next[1] = KEY_NEXT(key, 1);
   const bool xr = KEY_XR10(key);
   const bool xr2p = KEY_XR2P(key);
   const bool xr1p = KEY_XR1P(key);
   const bool f16 = KEY_F16(key);
   /* QuartzCore's downsample / narrow / separable blur passes (MFWS_OP_BLUR) store their weighted tap
    * sum unclamped: the weights need not sum to 1 and the RGBA16F source may hold extended-range
    * values, so an RGBA16F target keeps values outside [0, 1] (downsample_blur_4 replay: 1.2 vs 1.0) */
   const bool raw_out = KEY_OP(key) == MFWS_OP_SDF_OUT || KEY_OP(key) == MFWS_OP_COPY_CLAMP ||
                        KEY_OP(key) == MFWS_OP_CS_CAP_DS || KEY_OP(key) == MFWS_OP_CS_BLUR ||
                        KEY_OP(key) == MFWS_OP_BLUR || KEY_OP(key) == MFWS_OP_HDR_BACKDROP_QUARTER ||
                        (f16 && KEY_UNB(key));
   nir_variable *iu = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec4_type(), "v_uv");
   iu->data.location = VARYING_SLOT_VAR0;
   iu->data.interpolation = INTERP_MODE_SMOOTH;
   nir_variable *ic = nir_variable_create(b.shader, nir_var_shader_in, glsl_vec4_type(), "v_col");
   ic->data.location = VARYING_SLOT_VAR1;
   ic->data.interpolation = INTERP_MODE_SMOOTH;
   nir_variable *o = nir_variable_create(b.shader, nir_var_shader_out,
                                         xr ? glsl_uint_type() : glsl_vec4_type(),
                                         "color");
   o->data.location = FRAG_RESULT_DATA0;
   nir_variable *o1 = NULL;
   if (xr2p) {
      o1 = nir_variable_create(b.shader, nir_var_shader_out, glsl_uint_type(), "alpha");
      o1->data.location = FRAG_RESULT_DATA1;
   }
   nir_def *uv = nir_load_var(&b, iu);
   nir_def *col = nir_load_var(&b, ic);
   nir_def *uv0 = nir_channels(&b, uv, 0x3);
   nir_def *uv1 = nir_vec2(&b, nir_channel(&b, uv, 2), nir_channel(&b, uv, 3));
   nir_def *one = nir_imm_float(&b, 1.0f);
   nir_def *dst = key_reads_dst(key) ? tlb_dst(&b, xr, f16, xr2p, xr1p, raw_out) : NULL;
   nir_def *ma = nir_fmin(&b, nir_channel(&b, col, 3), one);
   nir_def *out;
   switch (KEY_OP(key)) {
   case MFWS_OP_GLASS: {
      /* frosted platter: light tint inside the rounded rect, brighter 1px rim */
      nir_def *g = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass)));
      nir_def *u = nir_channel(&b, uv0, 0), *v = nir_channel(&b, uv0, 1);
      nir_def *gr = nir_channel(&b, g, 2);
      nir_def *qx = nir_fsub(&b, nir_fabs(&b, u), nir_fsub(&b, nir_channel(&b, g, 0), gr));
      nir_def *qy = nir_fsub(&b, nir_fabs(&b, v), nir_fsub(&b, nir_channel(&b, g, 1), gr));
      nir_def *z = nir_imm_float(&b, 0.0f);
      nir_def *ox = nir_fmax(&b, qx, z), *oy = nir_fmax(&b, qy, z);
      nir_def *in = nir_fmin(&b, nir_fmax(&b, qx, qy), z);
      nir_def *d = nir_fsub(&b, nir_fadd(&b, nir_fsqrt(&b, nir_fadd(&b, nir_fmul(&b, ox, ox), nir_fmul(&b, oy, oy))), in),
                            gr);
      nir_def *aa = nir_fmax(&b, nir_fmax(&b, footprint(&b, u), footprint(&b, v)), nir_imm_float(&b, 1e-3f));
      nir_def *cov = nir_fsat(&b, nir_fsub(&b, nir_imm_float(&b, 0.5f), nir_fdiv(&b, d, aa)));
      nir_def *rim = nir_fmax(&b, nir_fsub(&b, one, nir_fabs(&b, nir_fadd_imm(&b, nir_fdiv(&b, d, aa), 1.0))), z);
      nir_def *okg = nir_ine_imm(&b, nir_channel(&b, g, 3), 0);
      cov = nir_bcsel(&b, okg, cov, one);
      rim = nir_bcsel(&b, okg, rim, z);
      nir_def *a = nir_fmul(&b, nir_fadd_imm(&b, nir_fmul_imm(&b, rim, 0.30), 0.16), cov);
      out = splat(&b, q8(&b, a));
      break;
   }
   case MFWS_OP_BLUR: {
      /* Looped multi-tap blur (1..8 taps via dp->cs_n; 1 pipeline for all tap counts, ~3 ms compile).
       * sym 1: every tap is also sampled at -offset; sym 2: at all four (+-du, +-dv) (same weight). */
      const bool div_a = (KEY_EXTRA(key) & 1u) != 0u;
      const unsigned sym = (KEY_EXTRA(key) >> 1) & 3u;
      nir_def *cnt = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(cs_n)));
      nir_variable *vk = nir_local_variable_create(b.impl, glsl_int_type(), "bl_k");
      nir_variable *vacc = nir_local_variable_create(b.impl, glsl_vec4_type(), "bl_acc");
      nir_store_var(&b, vk, nir_imm_int(&b, 0), 0x1);
      nir_store_var(&b, vacc, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
      nir_loop *lp = nir_push_loop(&b);
      nir_def *k = nir_load_var(&b, vk);
      nir_break_if(&b, nir_ige(&b, k, cnt));
      nir_def *off = ubo_load(&b, 2, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, k, 3), POFF(blur_off)));
      nir_def *wk = ubo_load(&b, 1, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, k, 2), POFF(blur_w)));
      nir_def *c = blur_sample(&b, key, nir_fadd(&b, uv0, off));
      if (sym == 1u) {
         c = nir_fadd(&b, c, blur_sample(&b, key, nir_fsub(&b, uv0, off)));
      } else if (sym == 2u) {
         nir_def *ox = nir_channel(&b, off, 0), *oy = nir_channel(&b, off, 1);
         c = nir_fadd(&b, c, blur_sample(&b, key, nir_fadd(&b, uv0, nir_vec2(&b, ox, nir_fneg(&b, oy)))));
         c = nir_fadd(&b, c, blur_sample(&b, key, nir_fadd(&b, uv0, nir_vec2(&b, nir_fneg(&b, ox), oy))));
         c = nir_fadd(&b, c, blur_sample(&b, key, nir_fsub(&b, uv0, off)));
      }
      nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), nir_fmul(&b, c, wk)), 0xf);
      nir_store_var(&b, vk, nir_iadd_imm(&b, k, 1), 0x1);
      nir_pop_loop(&b, lp);
      nir_def *acc = nir_load_var(&b, vacc);
      if (div_a) {
         nir_def *inv = nir_fdiv(&b, one, nir_fmax(&b, nir_channel(&b, acc, 3), nir_imm_float(&b, 0.001f)));
         acc = nir_fmul(&b, acc, inv);
      }
      nir_def *edr = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(blur_edr)));
      out = with_alpha(&b, nir_fmul(&b, nir_channels(&b, acc, 0x7), edr), nir_channel(&b, acc, 3));
      break;
   }
   case MFWS_OP_VBLUR: {
      const unsigned ex = KEY_EXTRA(key);
      const unsigned div = ex & 3u;
      const bool fill = (ex >> 2) & 1u;
      nir_def *u0 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(vb)));
      nir_def *u1 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(vb) + 16));
      nir_def *u2 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(vb) + 32));
      nir_def *edr = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(vb_edr)));
      nir_def *mx = one, *my = one;
      if (KEY_IN(key, 1) == MFWS_IN_TEX) {
         nir_def *m = sample(&b, 1, KEY_FMT(key, 1), KEY_LIN(key, 1), uv1);
         mx = fill ? nir_channel(&b, m, 0) : nir_channel(&b, m, 3);
         my = fill ? nir_channel(&b, m, 1) : nir_channel(&b, m, 3);
      }
      nir_def *r = nir_fmul(&b, nir_channel(&b, u0, 0), nir_fsat(&b, mx));
      nir_def *wy = nir_fsat(&b, my);
      nir_def *su = nir_channel(&b, uv0, 0), *sv = nir_channel(&b, uv0, 1);
      nir_def *c = vblur_box(&b, su, sv, r);
      if (div == 2u) {
         nir_def *n = vblur_box(&b, su, nir_fadd(&b, sv, nir_channel(&b, u0, 3)), r);
         nir_def *k = nir_fdiv(&b, one, nir_fmax(&b, nir_channel(&b, n, 3), nir_imm_float(&b, 0.001f)));
         c = nir_fmul(&b, c, k);
      } else if (div == 1u) {
         nir_def *k = nir_fdiv(&b, one, nir_fmax(&b, nir_channel(&b, c, 3), nir_imm_float(&b, 0.001f)));
         c = with_alpha(&b, nir_fmul(&b, nir_channels(&b, c, 0x7), k), one);
      }
      if (fill) {
         nir_def *f = vblur_box(&b, su, sv, nir_channel(&b, u2, 0));
         nir_def *ca = nir_channel(&b, c, 3);
         nir_def *ia = nir_fdiv(&b, one, nir_fmax(&b, ca, nir_imm_float(&b, 1e-4f)));
         nir_def *dk = nir_fmul(&b, nir_channel(&b, u2, 1), wy);
         nir_def *lt = nir_fmul(&b, nir_channel(&b, u2, 2), wy);
         nir_def *nm = nir_fsat(&b, nir_fmul(&b, nir_channel(&b, u2, 3), wy));
         nir_def *un = nir_fmul(&b, nir_channels(&b, c, 0x7), ia);
         // Recover straight color from the fill sample independently of
         // the smaller window. Its padding contributes zero coverage.
         nir_def *fa = nir_fmax(&b, nir_channel(&b, f, 3), nir_imm_float(&b, 1e-4f));
         nir_def *frgb = nir_fdiv(&b, nir_channels(&b, f, 0x7), fa);
         nir_def *lo = nir_fmin(&b, un, frgb);
         nir_def *hi = nir_fmax(&b, un, frgb);
         nir_def *wun = nir_fsub(&b, one, nir_fadd(&b, dk, lt));
         nir_def *x = nir_fadd(&b, nir_fadd(&b, nir_fmul(&b, lo, dk), nir_fmul(&b, hi, lt)), nir_fmul(&b, un, wun));
         x = nir_flrp(&b, x, frgb, nm);
         c = with_alpha(&b, nir_fmul(&b, x, ca), ca);
      }
      nir_def *fade = nir_fsat(&b, nir_fadd(&b, nir_fmul(&b, nir_channel(&b, u1, 2), r), nir_channel(&b, u1, 3)));
      out = with_alpha(&b, nir_fmul(&b, nir_channels(&b, c, 0x7), nir_fmul(&b, fade, edr)),
                       nir_fmul(&b, nir_channel(&b, c, 3), fade));
      break;
   }
   case MFWS_OP_COPY_CLAMP: {
      const unsigned mode = KEY_EXTRA(key) & 7u; /* 5 = mode 1 with a full-texture rect */
      nir_def *pi = ubo_load(&b, 4, 1, nir_imm_int(&b, 16));
      nir_def *w = nir_channel(&b, pi, 0), *h = nir_channel(&b, pi, 1), *pitch = nir_channel(&b, pi, 2);
      nir_def *rc = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(copy_rc)));
      nir_def *u = nir_channel(&b, uv0, 0), *v = nir_channel(&b, uv0, 1);
      if (mode == 5u) {
         /* fetch already clamps both integer coordinates to the texture.
          * A second, identical clamp and an outside test cannot affect it. */
         out = fetch(&b, 0, KEY_FMT(key, 0), nir_f2i32(&b, nir_ffloor(&b, u)),
                     nir_f2i32(&b, nir_ffloor(&b, v)), w, h, pitch);
         break;
      }
      if (mode == 4u) {
         u = nir_fmin(&b, nir_fmax(&b, u, nir_channel(&b, rc, 0)), nir_channel(&b, rc, 2));
         v = nir_fmin(&b, nir_fmax(&b, v, nir_channel(&b, rc, 1)), nir_channel(&b, rc, 3));
         out = cs_bilinear(&b, 0, KEY_FMT(key, 0), u, v, w, h, pitch);
         break;
      }
      nir_def *ix, *iy;
      nir_def *miss = nir_imm_false(&b);
      if (mode == 3u) {
         u = nir_fmin(&b, nir_fmax(&b, u, nir_channel(&b, rc, 0)), nir_channel(&b, rc, 2));
         v = nir_fmin(&b, nir_fmax(&b, v, nir_channel(&b, rc, 1)), nir_channel(&b, rc, 3));
         ix = nir_f2i32(&b, nir_ffloor(&b, u));
         iy = nir_f2i32(&b, nir_ffloor(&b, v));
      } else {
         ix = nir_f2i32(&b, nir_ffloor(&b, u));
         iy = nir_f2i32(&b, nir_ffloor(&b, v));
         nir_def *rx0 = nir_f2i32(&b, nir_channel(&b, rc, 0));
         nir_def *ry0 = nir_f2i32(&b, nir_channel(&b, rc, 1));
         nir_def *rx1 = nir_f2i32(&b, nir_channel(&b, rc, 2));
         nir_def *ry1 = nir_f2i32(&b, nir_channel(&b, rc, 3));
         if (mode == 0u) {
            miss = nir_ior(&b, nir_ior(&b, nir_ilt(&b, ix, rx0), nir_ilt(&b, rx1, ix)),
                           nir_ior(&b, nir_ilt(&b, iy, ry0), nir_ilt(&b, ry1, iy)));
         } else {
            if (mode == 2u) {
               nir_def *in_rc = nir_iand(&b, nir_iand(&b, nir_ige(&b, ix, rx0), nir_ige(&b, rx1, ix)),
                                         nir_iand(&b, nir_ige(&b, iy, ry0), nir_ige(&b, ry1, iy)));
               nir_def *mx = nir_bcsel(&b, nir_ilt(&b, ix, rx0), nir_isub(&b, nir_ishl_imm(&b, rx0, 1), ix), ix);
               mx = nir_bcsel(&b, nir_ilt(&b, rx1, mx), nir_isub(&b, nir_ishl_imm(&b, rx1, 1), mx), mx);
               nir_def *my = nir_bcsel(&b, nir_ilt(&b, iy, ry0), nir_isub(&b, nir_ishl_imm(&b, ry0, 1), iy), iy);
               my = nir_bcsel(&b, nir_ilt(&b, ry1, my), nir_isub(&b, nir_ishl_imm(&b, ry1, 1), my), my);
               ix = nir_bcsel(&b, in_rc, ix, mx);
               iy = nir_bcsel(&b, in_rc, iy, my);
            }
            ix = nir_imin(&b, nir_imax(&b, ix, rx0), rx1);
            iy = nir_imin(&b, nir_imax(&b, iy, ry0), ry1);
         }
      }
      nir_def *c = fetch_zero(&b, 0, KEY_FMT(key, 0), ix, iy, w, h, pitch);
      out = nir_bcsel(&b, miss, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), c);
      break;
   }
   case MFWS_OP_GLASS_TEX: {
      /* Texture-backed Liquid Glass (RV_FS_GLASS_TEX): tex[1] = SDF, optional tex[0] = backdrop,
       * optional GlassBackgroundUniforms face_cm0..2 / face_opacity / max_luma_complement. */
      const bool has_t0 = (KEY_EXTRA(key) & 1u) != 0u;
      const bool cm_ok = (KEY_EXTRA(key) & 2u) != 0u;
      const bool has_mlc = (KEY_EXTRA(key) & 4u) != 0u;
      nir_def *sd = sample(&b, 1, KEY_FMT(key, 1), KEY_LIN(key, 1), uv1);
      nir_def *pf1 = ubo_load(&b, 4, 1, nir_imm_int(&b, 32));
      nir_def *sx = nir_fmul(&b, footprint(&b, nir_channel(&b, uv1, 0)), nir_channel(&b, pf1, 2));
      nir_def *sy = nir_fmul(&b, footprint(&b, nir_channel(&b, uv1, 1)), nir_channel(&b, pf1, 3));
      nir_def *aa = nir_fmax(&b, nir_fmax(&b, sx, sy), nir_imm_float(&b, 0.5f));
      nir_def *d_aa = nir_fdiv(&b, nir_channel(&b, sd, 0), aa);
      nir_def *cov = nir_fmul(&b, nir_fsat(&b, nir_fsub(&b, nir_imm_float(&b, 0.5f), d_aa)),
                              nir_fsat(&b, nir_channel(&b, sd, 3)));
      nir_def *rim = nir_fsat(&b, nir_fsub(&b, one, nir_fabs(&b, nir_fadd(&b, d_aa, one))));
      nir_def *one3 = nir_imm_vec3(&b, 1.0f, 1.0f, 1.0f);
      if (has_t0) {
         nir_if *nif = nir_push_if(&b, nir_fgt_imm(&b, cov, 0.0));
         nir_def *pf0 = ubo_load(&b, 4, 1, nir_imm_int(&b, 0));
         nir_def *du = nir_fdiv(&b, nir_imm_float(&b, 1.5f), nir_channel(&b, pf0, 2));
         nir_def *dv = nir_fdiv(&b, nir_imm_float(&b, 1.5f), nir_channel(&b, pf0, 3));
         nir_def *u0 = nir_channel(&b, uv0, 0), *v0 = nir_channel(&b, uv0, 1);
         const unsigned f0 = KEY_FMT(key, 0);
         const bool l0 = KEY_LIN(key, 0);
         nir_def *cnt4 = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(cs_n)));
         nir_def *c0 = sample(&b, 0, f0, l0, uv0);
         /* Loop the 4 diagonal taps (±du, ±dv) to keep QPU size & compile time small */
         nir_variable *vk = nir_local_variable_create(b.impl, glsl_int_type(), "gt_k");
         nir_variable *vs4 = nir_local_variable_create(b.impl, glsl_vec4_type(), "gt_s4");
         nir_store_var(&b, vk, nir_imm_int(&b, 0), 0x1);
         nir_store_var(&b, vs4, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
         nir_loop *lp = nir_push_loop(&b);
         nir_def *k = nir_load_var(&b, vk);
         nir_break_if(&b, nir_ige(&b, k, cnt4));
         nir_def *su = nir_bcsel(&b, nir_ine_imm(&b, nir_iand_imm(&b, k, 1), 0),
                                 nir_fadd(&b, u0, du), nir_fsub(&b, u0, du));
         nir_def *sv = nir_bcsel(&b, nir_ine_imm(&b, nir_iand_imm(&b, k, 2), 0),
                                 nir_fadd(&b, v0, dv), nir_fsub(&b, v0, dv));
         nir_def *ck = sample(&b, 0, f0, l0, nir_vec2(&b, su, sv));
         nir_store_var(&b, vs4, nir_fadd(&b, nir_load_var(&b, vs4), ck), 0xf);
         nir_store_var(&b, vk, nir_iadd_imm(&b, k, 1), 0x1);
         nir_pop_loop(&b, lp);
         nir_def *bg4 = nir_fadd(&b, nir_fmul_imm(&b, c0, 0.4), nir_fmul_imm(&b, nir_load_var(&b, vs4), 0.15));
         nir_def *a0 = nir_channel(&b, bg4, 3);
         nir_def *unpre = nir_iand(&b, nir_fgt_imm(&b, a0, 1e-4), nir_flt_imm(&b, a0, 0.999));
         nir_def *rgb0 = nir_channels(&b, bg4, 0x7);
         nir_def *rgb = nir_bcsel(&b, unpre,
                                  nir_fdiv(&b, rgb0, nir_fmax(&b, a0, nir_imm_float(&b, 1e-4f))), rgb0);
         nir_def *in_col;
         if (cm_ok) {
            nir_def *cm0 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 0));
            nir_def *cm1 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 16));
            nir_def *cm2 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 32));
            nir_def *gp = ubo_load(&b, 2, 1, nir_imm_int(&b, POFF(glass_op)));
            nir_def *gop = nir_fmax(&b, nir_channel(&b, gp, 0), nir_imm_float(&b, 0.0f));
            nir_def *c = rgb;
            if (has_mlc) {
               nir_def *mlc = nir_channel(&b, gp, 1);
               nir_def *luma = nir_fadd(&b, nir_fadd(&b, nir_fmul_imm(&b, nir_channel(&b, rgb, 0), 0.212646),
                                                     nir_fmul_imm(&b, nir_channel(&b, rgb, 1), 0.715332)),
                                        nir_fmul_imm(&b, nir_channel(&b, rgb, 2), 0.0722046));
               nir_def *s = nir_fsat(&b, nir_fsub(&b, one, nir_fmul(&b, luma, mlc)));
               nir_def *k2 = nir_fadd(&b, one, nir_fmul_imm(&b, nir_fsub(&b, one, s), 0.300049));
               nir_def *sl = nir_fmul(&b, s, luma);
               nir_def *sl3 = nir_vec3(&b, sl, sl, sl);
               c = nir_fadd(&b, sl3, nir_fmul(&b, nir_fsub(&b, nir_fmul(&b, rgb, s), sl3), k2));
            }
            nir_def *mr = nir_fadd(&b, nir_fdot3(&b, nir_channels(&b, cm0, 0x7), c), nir_channel(&b, cm0, 3));
            nir_def *mg = nir_fadd(&b, nir_fdot3(&b, nir_channels(&b, cm1, 0x7), c), nir_channel(&b, cm1, 3));
            nir_def *mb = nir_fadd(&b, nir_fdot3(&b, nir_channels(&b, cm2, 0x7), c), nir_channel(&b, cm2, 3));
            nir_def *m = nir_vec3(&b, mr, mg, mb);
            rgb = nir_fadd(&b, rgb, nir_fmul(&b, nir_fsub(&b, m, rgb), gop));
            nir_def *rim_lift = nir_fmul_imm(&b, rim, 0.22);
            nir_def *frgb = nir_fmul(&b, nir_fsat(&b, nir_fadd(&b, rgb, nir_fmul(&b, nir_fsub(&b, one3, rgb), rim_lift))),
                                     cov);
            in_col = with_alpha(&b, frgb, cov);
         } else {
            nir_def *frost = nir_fadd_imm(&b, nir_fmul_imm(&b, rim, 0.25), 0.12);
            nir_def *frgb = nir_fmul(&b, nir_fsat(&b, nir_fadd(&b, rgb, nir_fmul(&b, nir_fsub(&b, one3, rgb), frost))),
                                     cov);
            in_col = with_alpha(&b, frgb, cov);
         }
         nir_push_else(&b, nif);
         nir_def *zc = nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f);
         nir_pop_if(&b, nif);
         out = nir_if_phi(&b, in_col, zc);
      } else if (cm_ok) {
         nir_def *cm0 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 0));
         nir_def *cm1 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 16));
         nir_def *cm2 = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(glass_cm) + 32));
         nir_def *gop = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(glass_op)));
         nir_def *bias = nir_fsat(&b, nir_vec3(&b, nir_channel(&b, cm0, 3), nir_channel(&b, cm1, 3),
                                               nir_channel(&b, cm2, 3)));
         nir_def *rim_lift = nir_fmul_imm(&b, rim, 0.25);
         nir_def *a1 = nir_fmul(&b, cov, nir_fmax(&b, gop, nir_imm_float(&b, 0.35f)));
         nir_def *c1 = with_alpha(&b, nir_fmul(&b, nir_fsat(&b, nir_fadd(&b, bias,
                                                                         nir_fmul(&b, nir_fsub(&b, one3, bias), rim_lift))),
                                               a1), a1);
         nir_def *a2 = q8(&b, nir_fmul(&b, nir_fadd_imm(&b, nir_fmul_imm(&b, rim, 0.30), 0.16), cov));
         out = nir_bcsel(&b, nir_fgt_imm(&b, gop, 0.0), c1, splat(&b, a2));
      } else {
         nir_def *a = nir_fmul(&b, nir_fadd_imm(&b, nir_fmul_imm(&b, rim, 0.30), 0.16), cov);
         out = splat(&b, q8(&b, a));
      }
      break;
   }
   case MFWS_OP_HDR_BACKDROP_QUARTER:
      if (KEY_EXTRA(key)) {
         nir_def *rc = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(copy_rc)));
         nir_def *pos = nir_ffloor(&b, nir_fadd_imm(&b, uv1, 0.5));
         nir_def *lo = nir_fge(&b, pos, nir_channels(&b, rc, 3));
         nir_def *hi = nir_flt(&b, pos, nir_channels(&b, rc, 12));
         nir_def *pass = nir_iand(&b, lo, hi);
         nir_if *inside = nir_push_if(&b, nir_iand(&b, nir_channel(&b, pass, 0), nir_channel(&b, pass, 1)));
         nir_def *color = hdr_backdrop_quarter(&b, uv0);
         nir_push_else(&b, inside);
         nir_def *zero = nir_imm_vec4(&b, 0, 0, 0, 0);
         nir_pop_if(&b, inside);
         out = nir_if_phi(&b, color, zero);
      } else {
         out = hdr_backdrop_quarter(&b, uv0);
      }
      break;
   case MFWS_OP_CS_CAP_DS: {
      /* Kbdsd_TimgXh_Isrc: 0=1-tap, 1=4-tap weighted (loop), 2=16-tap symmetric (loop) */
      const unsigned mode = KEY_EXTRA(key) & 3u;
      const unsigned f0 = KEY_FMT(key, 0);
      nir_def *pi = ubo_load(&b, 4, 1, nir_imm_int(&b, 16));
      nir_def *w = nir_channel(&b, pi, 0), *h = nir_channel(&b, pi, 1), *pitch = nir_channel(&b, pi, 2);
      nir_def *u = nir_channel(&b, uv0, 0), *v = nir_channel(&b, uv0, 1);
      if (mode == 0u) {
         out = cs_bilinear(&b, 0, f0, u, v, w, h, pitch);
      } else {
         nir_def *cnt = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(cs_n)));
         nir_variable *vk = nir_local_variable_create(b.impl, glsl_int_type(), "cap_k");
         nir_variable *vacc = nir_local_variable_create(b.impl, glsl_vec4_type(), "cap_acc");
         nir_store_var(&b, vk, nir_imm_int(&b, 0), 0x1);
         nir_store_var(&b, vacc, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
         nir_loop *lp = nir_push_loop(&b);
         nir_def *k = nir_load_var(&b, vk);
         nir_break_if(&b, nir_ige(&b, k, cnt));
         if (mode == 1u) {
            nir_def *ov = ubo_load(&b, 2, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, k, 3), POFF(blur_off)));
            nir_def *wk = ubo_load(&b, 1, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, k, 2), POFF(blur_w)));
            nir_def *t = cs_bilinear(&b, 0, f0, nir_fadd(&b, u, nir_channel(&b, ov, 0)),
                                     nir_fadd(&b, v, nir_channel(&b, ov, 1)), w, h, pitch);
            nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), nir_fmul(&b, t, wk)), 0xf);
         } else {
            nir_def *sub = nir_iand_imm(&b, k, 3);
            nir_def *qx = nir_iand_imm(&b, nir_ushr_imm(&b, k, 2), 1);
            nir_def *qy = nir_iand_imm(&b, nir_ushr_imm(&b, k, 3), 1);
            nir_def *ov = ubo_load(&b, 2, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, sub, 3), POFF(blur_off)));
            nir_def *dx = nir_channel(&b, ov, 0), *dy = nir_channel(&b, ov, 1);
            nir_def *sx = nir_bcsel(&b, nir_ine_imm(&b, qx, 0), nir_fsub(&b, u, dx), nir_fadd(&b, u, dx));
            nir_def *sy = nir_bcsel(&b, nir_ine_imm(&b, qy, 0), nir_fsub(&b, v, dy), nir_fadd(&b, v, dy));
            nir_def *t = cs_bilinear(&b, 0, f0, sx, sy, w, h, pitch);
            nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), t), 0xf);
         }
         nir_store_var(&b, vk, nir_iadd_imm(&b, k, 1), 0x1);
         nir_pop_loop(&b, lp);
         nir_def *acc = nir_load_var(&b, vacc);
         out = mode == 1u ? acc : nir_fmul_imm(&b, acc, 0.0625);
      }
      break;
   }
   case MFWS_OP_CS_BLUR: {
      /* QuartzCore compute blur/copy/downsample (looped):
       * mode 0=copy, 1=narrow_blur (any pairs 1..8), 2=downsample odd n, 3=downsample even n (2m x 2m via bilinear) */
      const unsigned mode = KEY_EXTRA(key) & 3u;
      const bool div_a = (KEY_EXTRA(key) & 4u) != 0u;
      const unsigned f0 = KEY_FMT(key, 0);
      nir_def *pi = ubo_load(&b, 4, 1, nir_imm_int(&b, 16));
      nir_def *w = nir_channel(&b, pi, 0), *h = nir_channel(&b, pi, 1), *pitch = nir_channel(&b, pi, 2);
      nir_def *rc = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(copy_rc)));
      nir_def *cs_p = ubo_load(&b, 4, 1, nir_imm_int(&b, POFF(blur_edr)));
      nir_def *edr = nir_channel(&b, cs_p, 0);
      nir_def *outside = nir_ine_imm(&b, nir_channel(&b, cs_p, 1), 0);
      nir_def *cs_n = nir_channel(&b, cs_p, 2);
      nir_def *inv_n2 = nir_channel(&b, cs_p, 3);
      nir_def *cx = nir_channel(&b, uv0, 0), *cy = nir_channel(&b, uv0, 1);
      nir_def *px = nir_f2i32(&b, nir_ffloor(&b, nir_channel(&b, uv1, 0)));
      nir_def *py = nir_f2i32(&b, nir_ffloor(&b, nir_channel(&b, uv1, 1)));
      nir_def *rx0 = nir_f2i32(&b, nir_channel(&b, rc, 0)), *ry0 = nir_f2i32(&b, nir_channel(&b, rc, 1));
      nir_def *rx1 = nir_f2i32(&b, nir_channel(&b, rc, 2)), *ry1 = nir_f2i32(&b, nir_channel(&b, rc, 3));
      nir_def *inside = nir_iand(&b, nir_iand(&b, nir_ige(&b, px, rx0), nir_ilt(&b, px, rx1)),
                                 nir_iand(&b, nir_ige(&b, py, ry0), nir_ilt(&b, py, ry1)));
      if (mode == 0u) {
         nir_if *nif = nir_push_if(&b, nir_ior(&b, inside, outside));
         nir_def *sc = cs_bilinear(&b, 0, f0, cx, cy, w, h, pitch);
         nir_push_else(&b, nif);
         nir_def *zc = nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f);
         nir_pop_if(&b, nif);
         out = nir_if_phi(&b, sc, zc);
      } else {
         nir_if *nif = nir_push_if(&b, inside);
         nir_def *in_col;
         if (mode == 1u) {
            /* narrow_blur: single loop k = 0 .. 2*pairs - 1 (even=c-off, odd=c+off) */
            nir_variable *vk = nir_local_variable_create(b.impl, glsl_int_type(), "nb_k");
            nir_variable *vacc = nir_local_variable_create(b.impl, glsl_vec4_type(), "nb_acc");
            nir_store_var(&b, vk, nir_imm_int(&b, 0), 0x1);
            nir_store_var(&b, vacc, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
            nir_loop *lp = nir_push_loop(&b);
            nir_def *k = nir_load_var(&b, vk);
            nir_break_if(&b, nir_ige(&b, k, cs_n));
            nir_def *pidx = nir_ushr_imm(&b, k, 1);
            nir_def *pos = nir_ine_imm(&b, nir_iand_imm(&b, k, 1), 0);
            nir_def *ov = ubo_load(&b, 2, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, pidx, 3), POFF(blur_off)));
            nir_def *wk = ubo_load(&b, 1, 1, nir_iadd_imm(&b, nir_ishl_imm(&b, pidx, 2), POFF(blur_w)));
            nir_def *ox = nir_channel(&b, ov, 0), *oy = nir_channel(&b, ov, 1);
            nir_def *sx = nir_bcsel(&b, pos, nir_fadd(&b, cx, ox), nir_fsub(&b, cx, ox));
            nir_def *sy = nir_bcsel(&b, pos, nir_fadd(&b, cy, oy), nir_fsub(&b, cy, oy));
            nir_def *t = cs_bilinear(&b, 0, f0, sx, sy, w, h, pitch);
            nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), nir_fmul(&b, t, wk)), 0xf);
            nir_store_var(&b, vk, nir_iadd_imm(&b, k, 1), 0x1);
            nir_pop_loop(&b, lp);
            nir_def *acc = nir_load_var(&b, vacc);
            if (div_a) {
               nir_def *inv = nir_fdiv(&b, one, nir_fmax(&b, nir_channel(&b, acc, 3), nir_imm_float(&b, 0.001f)));
               acc = nir_fmul(&b, acc, inv);
            }
            in_col = with_alpha(&b, nir_fmul(&b, nir_channels(&b, acc, 0x7), edr), nir_channel(&b, acc, 3));
         } else if (mode == 2u) {
            /* downsample odd n: nested j=0..n-1, i=0..n-1 calling fetch_zero */
            nir_def *hoff = nir_fsub(&b, nir_imm_float(&b, 0.5f), nir_fmul_imm(&b, nir_i2f32(&b, cs_n), 0.5));
            nir_def *x0 = nir_f2i32(&b, nir_ffloor(&b, nir_fadd(&b, cx, hoff)));
            nir_def *y0 = nir_f2i32(&b, nir_ffloor(&b, nir_fadd(&b, cy, hoff)));
            nir_variable *vj = nir_local_variable_create(b.impl, glsl_int_type(), "do_j");
            nir_variable *vi = nir_local_variable_create(b.impl, glsl_int_type(), "do_i");
            nir_variable *vacc = nir_local_variable_create(b.impl, glsl_vec4_type(), "do_acc");
            nir_store_var(&b, vj, nir_imm_int(&b, 0), 0x1);
            nir_store_var(&b, vacc, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
            nir_loop *lj = nir_push_loop(&b);
            nir_def *j = nir_load_var(&b, vj);
            nir_break_if(&b, nir_ige(&b, j, cs_n));
            nir_store_var(&b, vi, nir_imm_int(&b, 0), 0x1);
            nir_loop *li = nir_push_loop(&b);
            nir_def *i = nir_load_var(&b, vi);
            nir_break_if(&b, nir_ige(&b, i, cs_n));
            nir_def *t = fetch_zero(&b, 0, f0, nir_iadd(&b, x0, i), nir_iadd(&b, y0, j), w, h, pitch);
            nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), t), 0xf);
            nir_store_var(&b, vi, nir_iadd_imm(&b, i, 1), 0x1);
            nir_pop_loop(&b, li);
            nir_store_var(&b, vj, nir_iadd_imm(&b, j, 1), 0x1);
            nir_pop_loop(&b, lj);
            in_col = nir_fmul(&b, nir_load_var(&b, vacc), inv_n2);
         } else {
            /* downsample even n=2*m: nested j=0..m-1, i=0..m-1 calling 2x2 cs_bilinear */
            nir_def *hoff = nir_fsub(&b, nir_imm_float(&b, 0.5f), nir_i2f32(&b, cs_n));
            nir_def *x0 = nir_ffloor(&b, nir_fadd(&b, cx, hoff));
            nir_def *y0 = nir_ffloor(&b, nir_fadd(&b, cy, hoff));
            nir_variable *vj = nir_local_variable_create(b.impl, glsl_int_type(), "de_j");
            nir_variable *vi = nir_local_variable_create(b.impl, glsl_int_type(), "de_i");
            nir_variable *vacc = nir_local_variable_create(b.impl, glsl_vec4_type(), "de_acc");
            nir_store_var(&b, vj, nir_imm_int(&b, 0), 0x1);
            nir_store_var(&b, vacc, nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f), 0xf);
            nir_loop *lj = nir_push_loop(&b);
            nir_def *j = nir_load_var(&b, vj);
            nir_break_if(&b, nir_ige(&b, j, cs_n));
            nir_def *sy = nir_fadd(&b, y0, nir_i2f32(&b, nir_iadd_imm(&b, nir_ishl_imm(&b, j, 1), 1)));
            nir_store_var(&b, vi, nir_imm_int(&b, 0), 0x1);
            nir_loop *li = nir_push_loop(&b);
            nir_def *i = nir_load_var(&b, vi);
            nir_break_if(&b, nir_ige(&b, i, cs_n));
            nir_def *sx = nir_fadd(&b, x0, nir_i2f32(&b, nir_iadd_imm(&b, nir_ishl_imm(&b, i, 1), 1)));
            nir_def *t = cs_bilinear(&b, 0, f0, sx, sy, w, h, pitch);
            nir_store_var(&b, vacc, nir_fadd(&b, nir_load_var(&b, vacc), t), 0xf);
            nir_store_var(&b, vi, nir_iadd_imm(&b, i, 1), 0x1);
            nir_pop_loop(&b, li);
            nir_store_var(&b, vj, nir_iadd_imm(&b, j, 1), 0x1);
            nir_pop_loop(&b, lj);
            in_col = nir_fmul(&b, nir_load_var(&b, vacc), inv_n2);
         }
         nir_push_else(&b, nif);
         nir_if *nof = nir_push_if(&b, outside);
         nir_def *oc = cs_bilinear(&b, 0, f0, cx, cy, w, h, pitch);
         nir_push_else(&b, nof);
         nir_def *zc = nir_imm_vec4(&b, 0.0f, 0.0f, 0.0f, 0.0f);
         nir_pop_if(&b, nof);
         nir_def *out_col = nir_if_phi(&b, oc, zc);
         nir_pop_if(&b, nif);
         out = nir_if_phi(&b, in_col, out_col);
      }
      break;
   }
   default:
      out = reference_fragment_stages(&b, key, col, uv0, uv1, one, ma, dst);
      break;
   }
   if (KEY_OP(key) == MFWS_OP_COPY_CLAMP && KEY_CPROG(key, 0)) {
      nir_def *c = nir_channels(&b, out, 0x7);
      uint32_t prog = g_cprogs[KEY_CPROG(key, 0) - 1];
      for (int k = 0; k < MFWS_CPROG_OPS; k++)
         c = color_opcode(&b, (prog >> (5 * k)) & 31u, c, (int)PARAM_STRIDE + k * 7 * 16);
      out = with_alpha(&b, c, one);
   }
   if (KEY_SB(key) != SB_HW || xr)
      /* the uber shader feeds Bvcm the unclamped stage result (its alpha is the blend weight) */
      out = shader_blend(&b, KEY_SB(key),
                         (raw_out || KEY_SB(key) == SB_VCM) ? out : nir_fsat(&b, out), dst, raw_out);
   if (xr) {
      /* write mask (Metal R8 G4 B2 A1) on the decoded values, as rv_apply_wmask; encode 384 + 2 * c8 */
      nir_def *wm = ubo_load(&b, 1, 1, nir_imm_int(&b, POFF(blend) + 24));
      nir_def *ch[3];
      for (int i = 0; i < 3; i++) {
         nir_def *keep = nir_ieq_imm(&b, nir_iand_imm(&b, wm, 8 >> i), 0);
         ch[i] = nir_iadd_imm(&b, nir_ishl_imm(&b, to_u8(&b, nir_bcsel(&b, keep, nir_channel(&b, dst, i),
                                                                        nir_channel(&b, out, i))), 1), 384);
      }
      nir_def *pk = nir_ior(&b, nir_ior(&b, nir_ishl_imm(&b, ch[0], 20), nir_ishl_imm(&b, ch[1], 10)), ch[2]);
      if (xr2p) {
         nir_def *keep_a = nir_ieq_imm(&b, nir_iand_imm(&b, wm, 1), 0);
         nir_def *a8 = to_u8(&b, nir_bcsel(&b, keep_a, nir_channel(&b, dst, 3), nir_channel(&b, out, 3)));
         nir_def *zpk = nir_imm_int(&b, (384u << 20) | (384u << 10) | 384u);
         nir_store_var(&b, o, nir_bcsel(&b, nir_ieq_imm(&b, a8, 0), zpk, pk), 0x1);
         nir_store_var(&b, o1, a8, 0x1);
      } else if (xr1p) {
         nir_def *keep_a = nir_ieq_imm(&b, nir_iand_imm(&b, wm, 1), 0);
         nir_def *a8 = to_u8(&b, nir_bcsel(&b, keep_a, nir_channel(&b, dst, 3), nir_channel(&b, out, 3)));
         nir_store_var(&b, o, nir_bcsel(&b, nir_ieq_imm(&b, a8, 0), nir_imm_int(&b, 0), pk), 0x1);
      } else {
         nir_store_var(&b, o, pk, 0x1);
      }
   } else {
      nir_store_var(&b, o, (f16 && !raw_out) ? nir_fsat(&b, out) : out, 0xf);
   }
   return b.shader;
}

#undef color_program
#undef fetch
#undef fetch_zero
#undef cs_bilinear
#undef sample
#undef blur_sample
#undef tlb_dst
#undef vblur_box
