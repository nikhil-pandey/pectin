/* Native color builders from graphics/compositor/mfws.c at 2da7fdf. */
static nir_def *
max3(nir_builder *b, nir_def *v)
{
   return nir_fmax(b, nir_fmax(b, nir_channel(b, v, 0), nir_channel(b, v, 1)), nir_channel(b, v, 2));
}

/* ---- QuartzCore colour programs (UberShader::apply_color_opcode, fixed_frag_lph_cpf) ----
 * A video surface carries its primaries and transfer curve; QuartzCore converts it to the display's colour space
 * in the fragment shader, after Y'CbCr -> RGB and filtering: typically curve to linear (5), 3x3 matrix (1), curve
 * from linear (6). Curves work on |x| and give the sign back. p[] = 7 float4 per opcode. */
static nir_def *
cp_pow(nir_builder *b, nir_def *x, nir_def *y)
{
   /* log2 of 0 is never asked for; 2^-64 to any exponent used here is 0 in 10 bits */
   return nir_fpow(b, nir_fmax(b, x, nir_imm_float(b, 0x1p-64f)), y);
}

static nir_def *
cp_pow_imm(nir_builder *b, nir_def *x, float y)
{
   return cp_pow(b, x, nir_imm_floatN_t(b, y, 32));
}

static nir_def *
cp_sign(nir_builder *b, nir_def *x, nir_def *y) /* y with the sign of x */
{
   return nir_bcsel(b, nir_flt_imm(b, x, 0.0), nir_fneg(b, y), y);
}

static nir_def *
color_opcode(nir_builder *b, unsigned op, nir_def *c, int off)
{
#define P3(i) ubo_load(b, 3, 1, nir_imm_int(b, off + (i) * 16))
#define P4(i) ubo_load(b, 4, 1, nir_imm_int(b, off + (i) * 16))
#define PX() ubo_load(b, 1, 1, nir_imm_int(b, off))
   nir_def *x = nir_fabs(b, c);
   nir_def *zero = nir_imm_float(b, 0.0f);
   switch (op) {
   case 1: /* 3x3 matrix, columns, and bias */
      return nir_fadd(b, nir_fadd(b, nir_fmul(b, P3(0), nir_channel(b, c, 0)), nir_fmul(b, P3(1), nir_channel(b, c, 1))),
                      nir_fadd(b, nir_fmul(b, P3(2), nir_channel(b, c, 2)), P3(3)));
   case 2: return cp_sign(b, c, cp_pow(b, x, P3(0)));
   case 3:
   case 4: {
      nir_def *a = P3(1), *d = P3(2);
      nir_def *v = cp_pow(b, nir_fadd(b, nir_fmul(b, a, x), d), P3(0));
      nir_def *low = nir_flt(b, x, nir_fneg(b, nir_fdiv(b, d, a)));
      if (op == 3)
         return cp_sign(b, c, nir_bcsel(b, low, zero, v));
      nir_def *e = P3(3);
      return cp_sign(b, c, nir_bcsel(b, low, e, nir_fadd(b, v, e)));
   }
   case 5: {
      nir_def *v = cp_pow(b, nir_fadd(b, nir_fmul(b, P3(1), x), P3(2)), P3(0));
      return cp_sign(b, c, nir_bcsel(b, nir_flt(b, x, P3(4)), nir_fmul(b, P3(3), x), v));
   }
   case 6: {
      nir_def *v = cp_pow(b, nir_fadd(b, nir_fmul(b, P3(1), x), P3(2)), P3(0));
      return cp_sign(b, c, nir_bcsel(b, nir_flt(b, x, P3(4)), nir_fadd(b, nir_fmul(b, P3(3), x), P3(6)),
                                     nir_fadd(b, v, P3(5))));
   }
   case 13: { /* HLG signal -> scene linear, * p0.x */
      nir_def *hi = nir_fexp2(b, nir_fmul_imm(b, nir_fadd_imm(b, x, -0.5599107146263123), 5.5918164253234863 * M_LOG2E));
      hi = nir_fmul_imm(b, nir_fadd_imm(b, hi, 0.2846689224243164), 1.0 / 12.0);
      nir_def *lo = nir_fmul_imm(b, nir_fmul(b, x, x), 1.0 / 3.0);
      nir_def *v = nir_bcsel(b, nir_fgt_imm(b, x, 0.5), hi, lo);
      return nir_fmul(b, cp_sign(b, c, v), PX());
   }
   case 14: { /* p0.x * linear -> HLG signal */
      nir_def *v = nir_fmul(b, x, PX());
      nir_def *lo = nir_fsqrt(b, nir_fmul_imm(b, v, 3.0));
      nir_def *hi = nir_flog2(b, nir_fmax(b, nir_fadd_imm(b, nir_fmul_imm(b, v, 12.0), -0.2846689224243164),
                                          nir_imm_float(b, 0x1p-64f)));
      hi = nir_fadd_imm(b, nir_fmul_imm(b, hi, 0.17883276939392090 * M_LN2), 0.5599107146263123);
      return cp_sign(b, c, nir_bcsel(b, nir_fgt_imm(b, v, 1.0 / 12.0), hi, lo));
   }
   case 15: { /* PQ signal -> linear (1 = 10000 nits), * p0.x */
      nir_def *e = cp_pow_imm(b, x, 0x1.9f9b58p-7f /* 1/78.84 */);
      nir_def *q = nir_fdiv(b, nir_fadd_imm(b, e, -0.8359375),
                            nir_fadd_imm(b, nir_fmul_imm(b, e, -18.6875), 18.8515625));
      nir_def *v = nir_bcsel(b, nir_fgt_imm(b, q, 0.0), cp_pow_imm(b, q, 0x1.91c0aep+2f /* 1/0.1593 */), zero);
      v = nir_bcsel(b, nir_fge_imm(b, x, 1.0), nir_imm_float(b, 1.0f), v);
      return nir_fmul(b, cp_sign(b, c, v), PX());
   }
   case 16: { /* p0.x * linear -> PQ signal */
      nir_def *e = cp_pow_imm(b, nir_fmul(b, x, PX()), 0.1593020f);
      nir_def *q = nir_fdiv(b, nir_fadd_imm(b, nir_fmul_imm(b, e, 18.8515625), 0.8359375),
                            nir_fadd_imm(b, nir_fmul_imm(b, e, 18.6875), 1.0));
      return cp_sign(b, c, cp_pow_imm(b, q, 78.84375f));
   }
   case 17: { /* luminance scaling (HLG system gamma): c * p0.x * |dot((r, g, b, max), p1)|^p0.y */
      nir_def *p0 = P4(0), *p1 = P4(1);
      nir_def *l = nir_fadd(b, nir_fdot3(b, c, nir_channels(b, p1, 0x7)), nir_fmul(b, nir_channel(b, p1, 3), max3(b, c)));
      nir_def *f = cp_pow(b, nir_fmax(b, nir_fabs(b, l), nir_imm_float(b, 1e-4f)), nir_channel(b, p0, 1));
      return nir_fmul(b, c, nir_fmul(b, f, nir_channel(b, p0, 0)));
   }
   case 20: { /* tone curve on the largest channel: straight, quadratic Bezier, straight; then a power */
      nir_def *p0 = P4(0), *p1 = P4(1), *p2 = P4(2), *p3 = P4(3);
      nir_def *v = nir_fmul(b, c, nir_channel(b, p0, 0));
      nir_def *m = nir_fmax(b, max3(b, v), nir_imm_float(b, 1e-3f));
      nir_def *u = nir_fadd(b, nir_fmul(b, m, nir_channel(b, p0, 3)), nir_channel(b, p1, 0));
      u = nir_fmul(b, nir_fadd(b, nir_fsqrt(b, nir_fmax(b, u, zero)), nir_channel(b, p1, 1)), nir_channel(b, p1, 2));
      nir_def *w = nir_fsub(b, nir_imm_float(b, 1.0f), u);
      nir_def *mid = nir_fadd(b, nir_fmul(b, w, nir_channel(b, p2, 1)),
                              nir_fmul(b, nir_fmul_imm(b, nir_channel(b, p2, 2), 2.0), u));
      mid = nir_fadd(b, nir_fmul(b, mid, w), nir_fmul(b, nir_fmul(b, u, u), nir_channel(b, p2, 3)));
      nir_def *top = nir_fadd(b, nir_fmul(b, m, nir_channel(b, p3, 2)), nir_channel(b, p3, 1));
      nir_def *t = nir_bcsel(b, nir_flt(b, nir_channel(b, p0, 1), m), top, mid);
      t = nir_bcsel(b, nir_flt(b, m, nir_channel(b, p2, 0)), nir_fmul(b, m, nir_channel(b, p3, 0)), t);
      t = cp_pow(b, nir_fmul(b, t, nir_channel(b, p1, 3)), nir_channel(b, p3, 3));
      nir_def *lim = nir_channel(b, p0, 2);
      return nir_fmin(b, nir_fmul(b, v, nir_fdiv(b, nir_fmul(b, t, lim), m)), lim);
   }
   case MFWS_CP_TONE: {
      nir_def *p = P4(0);
      return nir_fsat(b, nir_fadd(b, nir_fmul(b, c, nir_channel(b, p, 0)), nir_channel(b, p, 1)));
   }
   default: return c;
   }
#undef P3
#undef P4
#undef PX
}

/* A program works on the colour without its alpha. Y'CbCr has alpha 1, and the alpha of an opaque image means nothing,
 * so there is nothing to divide by. */
static nir_def *
color_program(nir_builder *b, uint64_t key, unsigned s, nir_def *t)
{
   const unsigned id = KEY_CPROG(key, s);
   if (!id)
      return t;
   const uint32_t prog = g_cprogs[id - 1];
   const int block = (int)PARAM_STRIDE * (s && KEY_CPROG(key, 0) ? 2 : 1);
   nir_def *c = nir_channels(b, t, 0x7), *a = nir_channel(b, t, 3);
   const bool premultiplied = !mfws_fmt_is_ycc((int)KEY_FMT(key, s)) && KEY_IN(key, s) != MFWS_IN_XRG;
   if (premultiplied)
      c = nir_fmul(b, c, nir_frcp(b, nir_fmax(b, a, nir_imm_float(b, 1e-4f))));
   for (int k = 0; k < MFWS_CPROG_OPS; k++)
      c = color_opcode(b, (prog >> (5 * k)) & 31u, c, block + k * 7 * 16);
   if (KEY_CCLAMP(key, s))
      c = nir_fsat(b, c);
   if (premultiplied)
      c = nir_fmul(b, c, a);
   return with_alpha(b, c, a);
}

/* rv_vcm_m: QuartzCore vibrant_color_matrix of premultiplied s, scaled by k2. Matrix at param offset off:
 * 5 float4 columns (input r, g, b, a, bias), then (P0, P1). */
static nir_def *
vcm(nir_builder *b, int off, nir_def *s, nir_def *k2, bool clamp_rgb)
{
   nir_def *a = nir_channel(b, s, 3);
   nir_def *ia = nir_frcp(b, nir_fmax(b, a, nir_imm_float(b, 1e-6f)));
   nir_def *o = ubo_load(b, 4, 1, nir_imm_int(b, off + 64));
   for (int i = 0; i < 4; i++) {
      nir_def *x = i == 3 ? a : nir_fmul(b, nir_channel(b, s, i), ia);
      o = nir_fadd(b, o, nir_fmul(b, ubo_load(b, 4, 1, nir_imm_int(b, off + i * 16)), x));
   }
   nir_def *fa = nir_fmul(b, nir_fsat(b, nir_channel(b, o, 3)), k2);
   nir_def *rgb = nir_fmul(b, nir_channels(b, o, 0x7), fa);
   nir_def *p = ubo_load(b, 2, 1, nir_imm_int(b, off + 80));
   nir_def *p0 = nir_channel(b, p, 0), *p1 = nir_channel(b, p, 1);
   nir_def *u = nir_fdiv(b, rgb, nir_fmax(b, fa, nir_imm_float(b, 1e-6f)));
   nir_def *m = max3(b, u);
   nir_def *scaled = nir_bcsel(b, nir_flt(b, p0, m), nir_fmul(b, u, nir_fdiv(b, p0, m)), u);
   nir_def *clamped = nir_fmin(b, nir_fmax(b, u, nir_imm_float(b, -0.75f)), p0);
   u = nir_bcsel(b, nir_fgt_imm(b, p1, 0.0), scaled, clamped);
   rgb = nir_bcsel(b, nir_fgt_imm(b, p0, 0.0), nir_fmul(b, u, fa), rgb);
   /* UberShader::vibrant_color_matrix_sover clamps only through (P0, P1); on unbounded-range targets
    * RGB may leave [0, a] (down to -0.75 a with P0 > 0, unlimited with P0 <= 0) */
   if (clamp_rgb) {
      rgb = nir_fmin(b, nir_fmax(b, rgb, nir_imm_float(b, 0.0f)), nir_fmin(b, fa, nir_imm_float(b, 1.0f)));
      return with_alpha(b, rgb, nir_fsat(b, fa));
   }
   /* vibrant_color_matrix_sover: v = (rgb a', a') * k2 with k2 (the stage result, e.g. a dkf highlight sum)
    * not clamped - k2 > 1 extrapolates past the matrix colour in the following sover */
   return with_alpha(b, rgb, fa);
}

static nir_def *round_rgba(nir_builder *b, nir_def *v);

/* rv_texfn (op IMG): c = stage 0, t = min(colour.a, 1), other = stage 1 or the destination (MIX) */
static nir_def *
texfn(nir_builder *b, unsigned tf, nir_def *c, nir_def *t, nir_def *other)
{
   nir_def *k0 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(tf)));
   nir_def *a = nir_channel(b, c, 3);
   switch (tf) {
   case MFWS_TF_LUMC: {
      nir_def *ia = nir_frcp(b, nir_fmax(b, a, nir_imm_float(b, 1e-4f)));
      nir_def *u = nir_fmul(b, nir_channels(b, c, 0x7), ia);
      nir_def *l = nir_fsat(b, nir_fdot3(b, u, nir_imm_vec3(b, 0.2126f, 0.7152f, 0.0722f)));
      nir_def *y = nir_fadd(b, nir_fmul(b, nir_channel(b, k0, 0), l), nir_channel(b, k0, 1));
      y = nir_fadd(b, nir_fmul(b, y, l), nir_channel(b, k0, 2));
      y = nir_fsat(b, nir_fadd(b, nir_fmul(b, y, l), nir_channel(b, k0, 3)));
      nir_def *o = nir_fmul(b, nir_flrp(b, u, nir_vec3(b, y, y, y), t), a);
      return with_alpha(b, o, a);
   }
   case MFWS_TF_CM4: {
      /* The input already contains premultiplied RGBA. Alpha can contribute
       * to any output component, and the final column is a constant bias. */
      nir_def *sum = NULL;
      for (int i = 0; i < 4; ++i) {
         nir_def *column = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + i * 16));
         nir_def *term = round_rgba(b, nir_fmul(b, column, nir_channel(b, c, i)));
         sum = i ? round_rgba(b, nir_fadd(b, sum, term)) : term;
      }
      nir_def *bias = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 64));
      sum = round_rgba(b, nir_fadd(b, sum, bias));
      return with_alpha(b, nir_channels(b, sum, 7), nir_fsat(b, nir_channel(b, sum, 3)));
   }
   case MFWS_TF_CM3: {
      nir_def *k1 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(tf) + 16));
      nir_def *k2 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(tf) + 32));
      /* o[i] = k[i] r + k[3+i] g + k[6+i] b + k[9+i] a */
      nir_def *cr = nir_vec3(b, nir_channel(b, k0, 0), nir_channel(b, k0, 1), nir_channel(b, k0, 2));
      nir_def *cg = nir_vec3(b, nir_channel(b, k0, 3), nir_channel(b, k1, 0), nir_channel(b, k1, 1));
      nir_def *cb = nir_vec3(b, nir_channel(b, k1, 2), nir_channel(b, k1, 3), nir_channel(b, k2, 0));
      nir_def *ca = nir_vec3(b, nir_channel(b, k2, 1), nir_channel(b, k2, 2), nir_channel(b, k2, 3));
      nir_def *o = nir_fmul(b, cr, nir_channel(b, c, 0));
      o = nir_fadd(b, o, nir_fmul(b, cg, nir_channel(b, c, 1)));
      o = nir_fadd(b, o, nir_fmul(b, cb, nir_channel(b, c, 2)));
      o = nir_fadd(b, o, nir_fmul(b, ca, a));
      return with_alpha(b, nir_fmul(b, o, t), nir_fmul(b, a, t));
   }
   case MFWS_TF_SDRN: {
      nir_def *p = nir_channel(b, k0, 0), *q = nir_channel(b, k0, 1);
      nir_def *rgb = nir_channels(b, c, 0x7);
      nir_def *m1 = nir_fmax(b, max3(b, rgb), a);
      nir_def *o1 = nir_fmul(b, rgb, nir_fdiv(b, a, nir_fmax(b, m1, nir_imm_float(b, 1e-4f))));
      nir_def *u = nir_fmul(b, rgb, nir_frcp(b, nir_fmax(b, a, nir_imm_float(b, 1e-4f))));
      nir_def *m = max3(b, u);
      nir_def *sc = nir_bcsel(b, nir_iand(b, nir_flt(b, p, m), nir_fgt_imm(b, m, 0.0)), nir_fdiv(b, p, m),
                              nir_imm_float(b, 1.0f));
      nir_def *o2 = nir_fmul(b, nir_fmul(b, u, sc), a);
      nir_def *o = nir_bcsel(b, nir_feq_imm(b, p, 1.0), o1, o2);
      return with_alpha(b, nir_bcsel(b, nir_fgt_imm(b, q, 0.0), o, rgb), a);
   }
   case MFWS_TF_MIX:
      return nir_flrp(b, c, other, nir_fsat(b, k0));
   case MFWS_TF_GAIN: {
      nir_def *g = nir_fmax(b, nir_channel(b, k0, 0), nir_imm_float(b, 0.0f));
      nir_def *rgb = nir_fmin(b, nir_fmul(b, nir_channels(b, c, 0x7), g), a);
      return with_alpha(b, rgb, a);
   }
   case MFWS_TF_CM3NB: {
      nir_def *k1 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(tf) + 16));
      nir_def *k2 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(tf) + 32));
      nir_def *cr = nir_vec3(b, nir_channel(b, k0, 0), nir_channel(b, k0, 1), nir_channel(b, k0, 2));
      nir_def *cg = nir_vec3(b, nir_channel(b, k0, 3), nir_channel(b, k1, 0), nir_channel(b, k1, 1));
      nir_def *cb = nir_vec3(b, nir_channel(b, k1, 2), nir_channel(b, k1, 3), nir_channel(b, k2, 0));
      nir_def *o = nir_fmul(b, cr, nir_channel(b, c, 0));
      o = nir_fadd(b, o, nir_fmul(b, cg, nir_channel(b, c, 1)));
      o = nir_fadd(b, o, nir_fmul(b, cb, nir_channel(b, c, 2)));
      return with_alpha(b, o, a);
   }
   default:
      return c;
   }
}

/* rv_blend_factor (Metal enums), f a uniform int */
static nir_def *
blend_factor(nir_builder *b, nir_def *f, nir_def *sc, nir_def *dc, nir_def *sa, nir_def *da)
{
   nir_def *one = nir_imm_float(b, 1.0f);
   nir_def *v[11] = { nir_imm_float(b, 0.0f), one, sc, nir_fsub(b, one, sc), sa, nir_fsub(b, one, sa), dc,
                      nir_fsub(b, one, dc), da, nir_fsub(b, one, da), nir_fmin(b, sa, nir_fsub(b, one, da)) };
   nir_def *r = one;
   for (int i = 10; i >= 0; i--)
      r = nir_bcsel(b, nir_ieq_imm(b, f, i), v[i], r);
   return r;
}

static nir_def *
blend_op(nir_builder *b, nir_def *op, nir_def *s, nir_def *d)
{
   nir_def *r = nir_fadd(b, s, d);
   r = nir_bcsel(b, nir_ieq_imm(b, op, 1), nir_fsub(b, s, d), r);
   r = nir_bcsel(b, nir_ieq_imm(b, op, 2), nir_fsub(b, d, s), r);
   r = nir_bcsel(b, nir_ieq_imm(b, op, 3), nir_fmin(b, s, d), r);
   r = nir_bcsel(b, nir_ieq_imm(b, op, 4), nir_fmax(b, s, d), r);
   return nir_fsat(b, r);
}

/* f32 -> f16 -> f32 */
static nir_def *
round_half(nir_builder *b, nir_def *v)
{
   return nir_channel(b, nir_unpack_half_2x16(b, nir_pack_half_2x16_split(b, v, nir_imm_float(b, 0.0f))), 0);
}

static nir_def *
round_rgba(nir_builder *b, nir_def *v)
{
   nir_def *lo = nir_unpack_half_2x16(b, nir_pack_half_2x16(b, nir_channels(b, v, 3)));
   nir_def *hi = nir_unpack_half_2x16(b, nir_pack_half_2x16(b, nir_channels(b, v, 12)));
   return nir_vec4(b, nir_channel(b, lo, 0), nir_channel(b, lo, 1),
                   nir_channel(b, hi, 0), nir_channel(b, hi, 1));
}

/* The final blend in the shader. */
static nir_def *
shader_blend(nir_builder *b, unsigned sb, nir_def *s, nir_def *d, bool raw_out)
{
   nir_def *one = nir_imm_float(b, 1.0f);
   nir_def *sa = nir_channel(b, s, 3), *da = nir_channel(b, d, 3);
   switch (sb) {
   case SB_SOVER: {
      nir_def *r = nir_fadd(b, s, nir_fmul(b, d, nir_fsub(b, one, nir_fsat(b, sa))));
      return raw_out ? r : nir_fsat(b, r);
   }
   case SB_STATE: {
      nir_def *st0 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(blend)));
      nir_def *st1 = ubo_load(b, 2, 1, nir_imm_int(b, POFF(blend) + 16));
      nir_def *ch[4];
      for (int i = 0; i < 4; i++) {
         nir_def *sc = nir_channel(b, s, i), *dc = nir_channel(b, d, i);
         nir_def *fs = blend_factor(b, i == 3 ? nir_channel(b, st0, 3) : nir_channel(b, st0, 0), sc, dc, sa, da);
         nir_def *fd = blend_factor(b, i == 3 ? nir_channel(b, st1, 0) : nir_channel(b, st0, 1), sc, dc, sa, da);
         ch[i] = blend_op(b, i == 3 ? nir_channel(b, st1, 1) : nir_channel(b, st0, 2), nir_fmul(b, sc, fs),
                          nir_fmul(b, dc, fd));
      }
      return nir_vec4(b, ch[0], ch[1], ch[2], ch[3]);
   }
   case SB_PLUSD: {
      /* out = D (1 - Sa) + max(0, S - Sa + Sa D); a = Sa + Da - Sa Da */
      nir_def *sad = nir_fmul(b, d, sa);
      nir_def *t = nir_fmax(b, nir_fadd(b, nir_fsub(b, s, splat(b, sa)), sad), nir_imm_float(b, 0.0f));
      nir_def *o = nir_fmin(b, nir_fadd(b, nir_fsub(b, d, sad), t), one);
      nir_def *oa = nir_fsat(b, nir_fsub(b, nir_fadd(b, sa, da), nir_fmul(b, sa, da)));
      return nir_bcsel(b, nir_feq_imm(b, sa, 0.0), d, with_alpha(b, o, oa));
   }
   case SB_VCM: {
      nir_def *ok = ubo_load(b, 1, 1, nir_imm_int(b, POFF(bvcm_ok)));
      nir_def *v = vcm(b, POFF(bvcm), d, sa, false);
      nir_def *o = nir_fadd(b, v, nir_fmul(b, d, nir_fsub(b, one, nir_channel(b, v, 3))));
      /* the uber shader saturates only alpha after the sover */
      o = raw_out ? with_alpha(b, nir_channels(b, o, 0x7), nir_fsat(b, nir_channel(b, o, 3))) : nir_fsat(b, o);
      /* (8-bit targets: the store clamps, as the unorm attachment does for the uber shader) */
      return nir_bcsel(b, nir_ine_imm(b, ok, 0), o, d);
   }
   case SB_CDG: {
      /* rv_blend_cdg: ColorDodge premultiplied ("Bcdg") */
      nir_def *inv_s = nir_fsub(b, one, sa), *inv_d = nir_fsub(b, one, da);
      nir_def *sa2 = nir_fmul(b, sa, sa);
      nir_def *srgb = nir_channels(b, s, 0x7), *drgb = nir_channels(b, d, 0x7);
      nir_def *base = nir_fadd(b, nir_fmul(b, drgb, inv_s), nir_fmul(b, srgb, inv_d));
      nir_def *den = nir_fmax(b, nir_fsub(b, nir_vec3(b, sa, sa, sa), srgb), nir_imm_float(b, 1e-4f));
      nir_def *bb = nir_fmin(b, nir_fdiv(b, nir_fmul(b, drgb, sa2), den), sa);
      nir_def *oa = nir_fadd(b, nir_fadd(b, nir_fmul(b, da, inv_s), nir_fmul(b, sa, inv_d)), nir_fmul(b, sa, da));
      return nir_fsat(b, with_alpha(b, nir_fadd(b, base, bb), oa));
   }
   case SB_ADC: {
      nir_def *sum = round_rgba(b, nir_fadd(b, round_rgba(b, s), d));
      if (!raw_out)
         return nir_fsat(b, sum);
      /* All three channels share the headroom of the brightest destination component. */
      nir_def *peak = nir_fmax(b, nir_channel(b, d, 0),
                               nir_fmax(b, nir_channel(b, d, 1), nir_channel(b, d, 2)));
      nir_def *limit = nir_fmax(b, nir_imm_float(b, 1.1591796875f),
                                round_half(b, nir_fadd_imm(b, peak, 0.1590576171875f)));
      return with_alpha(b, nir_fmin(b, nir_channels(b, sum, 7), limit),
                        nir_fsat(b, nir_channel(b, sum, 3)));
   }
   case SB_DRK: {
      /* UberShader Darken (blend_function 30, "Bdrk"), premultiplied:
       * rgb = min(s Da, d Sa) + s (1 - Da) + d (1 - Sa); a = sat(Sa + Da - Sa Da) */
      nir_def *srgb = nir_channels(b, s, 0x7), *drgb = nir_channels(b, d, 0x7);
      nir_def *m = nir_fmin(b, nir_fmul(b, srgb, nir_vec3(b, da, da, da)), nir_fmul(b, drgb, nir_vec3(b, sa, sa, sa)));
      nir_def *rgb = nir_fadd(b, m, nir_fadd(b, nir_fmul(b, srgb, nir_fsub(b, one, da)),
                                                nir_fmul(b, drgb, nir_fsub(b, one, sa))));
      nir_def *oa = nir_fsat(b, nir_fsub(b, nir_fadd(b, sa, da), nir_fmul(b, sa, da)));
      return with_alpha(b, raw_out ? rgb : nir_fsat(b, rgb), oa);
   }
   case SB_SDFU: {
      /* rv_sdf_union(src, dst, sdf_k) */
      nir_def *k = ubo_load(b, 1, 1, nir_imm_int(b, POFF(sdf_k)));
      nir_def *empty = nir_feq_imm(b, da, 0.0);
      nir_def *d0 = nir_bcsel(b, empty, nir_imm_float(b, 10000.0f), nir_channel(b, d, 0));
      nir_def *d1 = nir_bcsel(b, empty, nir_imm_float(b, 0.0f), nir_channel(b, d, 1));
      nir_def *d2 = nir_bcsel(b, empty, nir_imm_float(b, 0.0f), nir_channel(b, d, 2));
      nir_def *s0 = nir_channel(b, s, 0), *s1 = nir_channel(b, s, 1), *s2 = nir_channel(b, s, 2);
      nir_def *dot = nir_fadd(b, nir_fmul(b, s1, d1), nir_fmul(b, s2, d2));
      nir_def *kk = nir_fmul(b, nir_fsat(b, nir_fsub(b, nir_imm_float(b, 0.5f), nir_fmul_imm(b, dot, 0.5))), k);
      nir_def *h_sm = nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, nir_fmul_imm(b, nir_fsub(b, d0, s0), 0.5),
                                                           nir_fmax(b, kk, nir_imm_float(b, 1e-9f))), 0.5));
      nir_def *h_hd = nir_bcsel(b, nir_flt(b, s0, d0), one, nir_imm_float(b, 0.0f));
      nir_def *h = nir_bcsel(b, nir_fgt_imm(b, kk, 0.0), h_sm, h_hd);
      nir_def *o0 = nir_fsub(b, nir_flrp(b, d0, s0, h), nir_fmul(b, kk, nir_fmul(b, h, nir_fsub(b, one, h))));
      return nir_vec4(b, o0, nir_flrp(b, d1, s1, h), nir_flrp(b, d2, s2, h), one);
   }
   default:
      return s;
   }
}
