/* Stage inputs and fragment cases from graphics/compositor/mfws.c at 8caee5f.
 * The switch borrows its builder and calls the corresponding pre-port color helpers. */
/* rv_edge_cov: clamp(d / px + 0.5) (a hard edge when px ~ 0) */
static nir_def *
edge_cov(nir_builder *b, nir_def *d, nir_def *px)
{
   nir_def *soft = nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, d, nir_fmax(b, px, nir_imm_float(b, 1e-9f))), 0.5));
   nir_def *hard = nir_bcsel(b, nir_fge_imm(b, d, 0.0), nir_imm_float(b, 1.0f), nir_imm_float(b, 0.0f));
   return nir_bcsel(b, nir_flt_imm(b, px, 1e-9), hard, soft);
}

/* pixel footprint of texcoord a: length(ddx(a), ddy(a)) (the stand-in's pu/pv) */
static nir_def *
footprint(nir_builder *b, nir_def *a)
{
   nir_def *dx = nir_ddx(b, a), *dy = nir_ddy(b, a);
   return nir_fsqrt(b, nir_fadd(b, nir_fmul(b, dx, dx), nir_fmul(b, dy, dy)));
}

/* rv_rr_gaussian: analytic rounded-rect shadow coverage, K = st[s][0..6] */
static nir_def *
rr_gaussian(nir_builder *b, nir_def *u, nir_def *v, unsigned s)
{
   nir_def *k0 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(st) + (int)s * 48));
   nir_def *k1 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(st) + (int)s * 48 + 16));
   nir_def *x = nir_fabs(b, u), *y = nir_fabs(b, v);
   nir_def *r = nir_fsqrt(b, nir_fadd(b, nir_fmul(b, x, x), nir_fmul(b, y, y)));
   nir_def *mn = nir_fmin(b, x, y), *mx = nir_fmax(b, x, y);
   nir_def *t = nir_bcsel(b, nir_flt_imm(b, mx, 1e-12), nir_imm_float(b, 0.0f), nir_fdiv(b, mn, mx));
   t = nir_fsat(b, t);
   nir_def *t2 = nir_fmul(b, t, t);
   nir_def *poly = nir_fadd(b, nir_fmul(b, nir_channel(b, k0, 0), t), nir_channel(b, k0, 1));
   poly = nir_fadd(b, nir_fmul(b, poly, t), nir_channel(b, k0, 2));
   poly = nir_fadd(b, nir_fmul(b, poly, t), nir_channel(b, k0, 3));
   poly = nir_fadd(b, nir_fmul(b, poly, t), nir_channel(b, k1, 0));
   nir_def *d = nir_fsub(b, nir_fadd_imm(b, r, -1.0), nir_fmul(b, nir_fmul(b, r, t2), poly));
   nir_def *g = nir_fadd(b, nir_fmul(b, nir_fmul(b, nir_fsub(b, nir_imm_float(b, 3.0f), nir_fmul_imm(b, t, 2.0)), t2),
                                     nir_channel(b, k1, 2)),
                         nir_channel(b, k1, 1));
   d = nir_fmul(b, d, g);
   nir_def *h = nir_fsat(b, nir_fadd_imm(b, nir_fmul_imm(b, d, 0.25), 0.5));
   nir_def *e = nir_fadd_imm(b, nir_fmul_imm(b, h, 4.0), -2.0), *e2 = nir_fmul(b, e, e);
   nir_def *q = nir_fadd_imm(b, nir_fmul_imm(b, e2, 0.0029545), -0.0344543);
   q = nir_fadd_imm(b, nir_fmul(b, q, e2), 0.1682129);
   q = nir_fadd_imm(b, nir_fmul(b, q, e2), -0.5605469);
   return nir_fsat(b, nir_fadd_imm(b, nir_fmul(b, q, e), 0.5));
}

/* Signed distance and normal for a rectangular input. */
static nir_def *
sdf_image(nir_builder *b, nir_def *u, nir_def *v)
{
   nir_def *a0 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(st)));
   nir_def *a1 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(st) + 16));
   nir_def *zero = nir_imm_float(b, 0.0f), *one = nir_imm_float(b, 1.0f);
   nir_def *ax = nir_fabs(b, u), *ay = nir_fabs(b, v);
   nir_def *sx = nir_bcsel(b, nir_fge_imm(b, u, 0.0), one, nir_imm_float(b, -1.0f));
   nir_def *sy = nir_bcsel(b, nir_fge_imm(b, v, 0.0), one, nir_imm_float(b, -1.0f));
   nir_def *r0, *r1, *r2;
   nir_def *qx = nir_fsub(b, ax, nir_channel(b, a0, 0));
   nir_def *qy = nir_fsub(b, ay, nir_channel(b, a0, 1));
   nir_def *qgt = nir_flt(b, qy, qx);
   r0 = nir_fmax(b, qx, qy);
   r1 = nir_bcsel(b, qgt, one, zero);
   r2 = nir_bcsel(b, qgt, zero, one);
   nir_def *n1x = nir_fmul(b, r1, sx), *n1y = nir_fmul(b, r2, sy);
   nir_def *a0y = nir_channel(b, a0, 1);
   nir_def *n2x = u;
   nir_def *n2y = nir_bcsel(b, nir_fneu(b, a0y, zero), nir_fdiv(b, nir_fmul(b, nir_channel(b, a0, 0), v), a0y), v);
   nir_def *l2 = nir_fadd(b, nir_fmul(b, n2x, n2x), nir_fmul(b, n2y, n2y));
   nir_def *il2 = nir_bcsel(b, nir_fgt_imm(b, l2, 0.0), nir_fdiv(b, one, nir_fsqrt(b, l2)), one);
   n2x = nir_fmul(b, n2x, il2); n2y = nir_fmul(b, n2y, il2);
   nir_def *rnd = nir_channel(b, a0, 3);
   nir_def *nx = nir_flrp(b, n1x, n2x, rnd), *ny = nir_flrp(b, n1y, n2y, rnd);
   nir_def *ln = nir_fadd(b, nir_fmul(b, nx, nx), nir_fmul(b, ny, ny));
   nir_def *iln = nir_bcsel(b, nir_fgt_imm(b, ln, 0.0), nir_fdiv(b, one, nir_fsqrt(b, ln)), one);
   nx = nir_fmul(b, nx, iln); ny = nir_fmul(b, ny, iln);
   nir_def *ox = nir_fadd(b, nir_fmul(b, nir_channel(b, a1, 0), nx), nir_fmul(b, nir_channel(b, a1, 1), ny));
   nir_def *oy = nir_fadd(b, nir_fmul(b, nir_channel(b, a1, 2), nx), nir_fmul(b, nir_channel(b, a1, 3), ny));
   return nir_vec4(b, r0, ox, oy, one);
}

/* rv_sdf_sample: stage-0 SDF sample -> vec4(d, nx, ny, a) */
static nir_def *
sdf_sample(nir_builder *b, uint64_t key, nir_def *uv0)
{
   const unsigned in = KEY_IN(key, 0);
   if (in == MFWS_IN_RSD)
      return sdf_image(b, nir_channel(b, uv0, 0), nir_channel(b, uv0, 1));
   nir_def *t = sample(b, 0, KEY_FMT(key, 0), KEY_LIN(key, 0), uv0);
   if (in == MFWS_IN_DFR) {
      nir_def *a = ubo_load(b, 4, 1, nir_imm_int(b, POFF(st)));
      return nir_vec4(b, nir_fadd(b, nir_fmul(b, nir_channel(b, a, 0), nir_channel(b, t, 0)), nir_channel(b, a, 1)),
                      nir_fadd(b, nir_fmul(b, nir_channel(b, a, 2), nir_channel(b, t, 1)), nir_channel(b, a, 3)),
                      nir_fadd(b, nir_fmul(b, nir_channel(b, a, 2), nir_channel(b, t, 2)), nir_channel(b, a, 3)),
                      nir_imm_float(b, 1.0f));
   }
   if (in == MFWS_IN_DFA) {
      nir_def *a = ubo_load(b, 2, 1, nir_imm_int(b, POFF(st)));
      return nir_vec4(b, nir_fadd(b, nir_fmul(b, nir_channel(b, a, 0), nir_channel(b, t, 3)), nir_channel(b, a, 1)),
                      nir_channel(b, t, 1), nir_channel(b, t, 2), nir_imm_float(b, 1.0f));
   }
   return t;
}

static nir_def *
sdf_rim_cov(nir_builder *b, nir_def *d, nir_def *fw, nir_def *w, nir_def *soft)
{
   nir_def *zero = nir_imm_float(b, 0.0f);
   fw = nir_fmax(b, fw, nir_imm_float(b, 1e-4f));
   nir_def *a = nir_fmul(b, nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, nir_fsub(b, w, d), fw), 0.5)),
                         nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, d, fw), 0.5)));
   nir_def *t = nir_bcsel(b, nir_fneu(b, w, zero),
                          nir_fsat(b, nir_fdiv(b, nir_fsub(b, d, nir_fmul_imm(b, fw, 0.25)), w)), zero);
   nir_def *e = nir_fadd_imm(b, nir_fmul_imm(b, nir_fsat(b, nir_fadd_imm(b, nir_fmul_imm(b, t, 0.5), 0.5)), 4.0), -2.0);
   nir_def *e2 = nir_fmul(b, e, e);
   nir_def *q = nir_fadd_imm(b, nir_fmul_imm(b, e2, 0.0029545), -0.0344543);
   q = nir_fadd_imm(b, nir_fmul(b, q, e2), 0.1682129);
   q = nir_fadd_imm(b, nir_fmul(b, q, e2), -0.5605469);
   nir_def *asoft = nir_fsat(b, nir_fmul(b, nir_fmul_imm(b, a, 2.0), nir_fadd_imm(b, nir_fmul(b, q, e), 0.5)));
   return nir_bcsel(b, nir_fneu(b, soft, zero), asoft, nir_fsat(b, a));
}

static nir_def *
dkf_band(nir_builder *b, nir_def *L, nir_def *fw, nir_def *W, nir_def *lit, nir_def *T, nir_def *soft)
{
   nir_def *zero = nir_imm_float(b, 0.0f), *one = nir_imm_float(b, 1.0f);
   nir_def *t = nir_bcsel(b, nir_fneu(b, W, zero), nir_fsat(b, nir_fdiv(b, L, W)), one);
   nir_def *f0 = nir_bcsel(b, nir_flt(b, t, one), one, zero);
   nir_def *f = nir_flrp(b, f0, nir_fsub(b, one, t), soft);
   nir_def *aa = nir_fmul(b, nir_fmul(b, nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, L, fw), 0.5)), f),
                          nir_fsat(b, nir_fadd_imm(b, nir_fdiv(b, nir_fsub(b, W, L), fw), 0.5)));
   nir_def *den = nir_fmax(b, nir_fsub(b, one, T), nir_imm_float(b, 1e-4f));
   return nir_fmul(b, aa, nir_fsat(b, nir_fdiv(b, nir_fsub(b, lit, T), den)));
}

static nir_def *
stage_input(nir_builder *b, uint64_t key, unsigned s, nir_def *uv, nir_def *dst)
{
   const unsigned in = KEY_IN(key, s);
   nir_def *one = nir_imm_float(b, 1.0f), *zero = nir_imm_float(b, 0.0f);
   if (mfws_in_textured((int)in)) {
      nir_def *t = color_program(b, key, s, sample(b, s, KEY_FMT(key, s), KEY_LIN(key, s), uv));
      nir_def *green = nir_channel(b, t, KEY_FMT(key, s) == MFWS_FMT_RG8 ? 3 : 1);
      switch (in) {
      case MFWS_IN_XRG: return nir_vec4(b, nir_channel(b, t, 0), nir_channel(b, t, 1), nir_channel(b, t, 2), one);
      case MFWS_IN_SXR: return nir_vec4(b, green, nir_channel(b, t, 0), nir_channel(b, t, 3), one);
      case MFWS_IN_SAR: return nir_vec4(b, green, nir_channel(b, t, 0), nir_channel(b, t, 3), nir_channel(b, t, 2));
      case MFWS_IN_ARA: return nir_vec4(b, nir_channel(b, t, 3), nir_channel(b, t, 2), green, nir_channel(b, t, 0));
      case MFWS_IN_ARX: return nir_vec4(b, nir_channel(b, t, 3), nir_channel(b, t, 2), green, one);
      case MFWS_IN_AAAA: return splat(b, nir_channel(b, t, 3));
      case MFWS_IN_RRRR: return splat(b, nir_channel(b, t, 0));
      case MFWS_IN_GGGG: return splat(b, green);
      case MFWS_IN_BBBB: return splat(b, nir_channel(b, t, 2));
      case MFWS_IN_INV: return nir_fsub(b, splat(b, one), t);
      case MFWS_IN_AAA1: {
         nir_def *a = nir_channel(b, t, 3);
         return nir_vec4(b, a, a, a, one);
      }
      case MFWS_IN_RRR1: {
         nir_def *r = nir_channel(b, t, 0);
         return nir_vec4(b, r, r, r, one);
      }
      case MFWS_IN_RRRG: {
         nir_def *r = nir_channel(b, t, 0);
         return nir_vec4(b, r, r, r, green);
      }
      default: return t;
      }
   }
   nir_def *u = nir_channel(b, uv, 0), *v = nir_channel(b, uv, 1);
   switch (in) {
   case MFWS_IN_BLK: return nir_vec4(b, zero, zero, zero, one);
   case MFWS_IN_ZERO: return splat(b, zero);
   case MFWS_IN_DST: return dst;
   case MFWS_IN_CIR: {
      nir_def *r = nir_fsqrt(b, nir_fadd(b, nir_fmul(b, u, u), nir_fmul(b, v, v)));
      nir_def *p = nir_fmul_imm(b, nir_fadd(b, footprint(b, u), footprint(b, v)), 0.5);
      return splat(b, edge_cov(b, nir_fsub(b, one, r), p));
   }
   case MFWS_IN_SQR: {
      nir_def *cu = edge_cov(b, nir_fsub(b, one, nir_fabs(b, u)), footprint(b, u));
      nir_def *cv = edge_cov(b, nir_fsub(b, one, nir_fabs(b, v)), footprint(b, v));
      return splat(b, nir_fmul(b, cu, cv));
   }
   case MFWS_IN_RRG: return splat(b, rr_gaussian(b, u, v, s));
   case MFWS_IN_RSD: {
      /* rect_sdf_image distance, coverage sat(0.5 - d) */
      nir_def *a = ubo_load(b, 2, 1, nir_imm_int(b, POFF(st) + (int)s * 48));
      nir_def *d = nir_fmax(b, nir_fsub(b, nir_fabs(b, u), nir_channel(b, a, 0)),
                            nir_fsub(b, nir_fabs(b, v), nir_channel(b, a, 1)));
      return splat(b, nir_fsat(b, nir_fsub(b, nir_imm_float(b, 0.5f), d)));
   }
   case MFWS_IN_REF: {
      nir_def *fw = nir_fmax(b, nir_fmax(b, footprint(b, u), footprint(b, v)), nir_imm_float(b, 1e-4f));
      nir_def *d = nir_fsub(b, nir_fmax(b, nir_fabs(b, u), nir_fabs(b, v)), one);
      return splat(b, nir_fsat(b, nir_fsub(b, nir_imm_float(b, 0.5f), nir_fdiv(b, d, fw))));
   }
   default: return splat(b, one); /* WHT */
   }
}

static nir_def *
reference_fragment_stages(nir_builder *b, uint64_t key, nir_def *col, nir_def *uv0, nir_def *uv1, nir_def *one,
                          nir_def *ma, nir_def *dst)
{
   nir_def *out;
   switch (KEY_OP(key)) {
   case MFWS_OP_IMG: {
      if (KEY_TF(key) == MFWS_TF_CMA) {
         nir_def *cs = nir_fsat(b, col);
         nir_def *ca = nir_channel(b, cs, 3);
         out = with_alpha(b, nir_fmul(b, nir_channels(b, cs, 0x7), ca), ca);
         break;
      }
      nir_def *c = stage_input(b, key, 0, uv0, dst);
      if (KEY_TF(key) == MFWS_TF_NONE)
         out = nir_fmul(b, c, col);
      else
         out = texfn(b, KEY_TF(key), c, nir_fmax(b, ma, nir_imm_float(b, 0.0f)),
                     KEY_TF(key) == MFWS_TF_MIX ? stage_input(b, key, 1, uv1, dst) : NULL);
      break;
   }
   case MFWS_OP_MUA:
   case MFWS_OP_M1A: {
      nir_def *m = nir_channel(b, stage_input(b, key, 1, uv1, dst), 3);
      if (KEY_OP(key) == MFWS_OP_M1A)
         m = nir_fsub(b, one, m);
      nir_def *tinted = nir_fmul(b, stage_input(b, key, 0, uv0, dst), col);
      out = nir_fmul(b, KEY_SB(key) == SB_ADC ? round_rgba(b, tinted) : tinted, splat(b, m));
      break;
   }
   case MFWS_OP_SHADOW: {
      nir_def *z = nir_imm_float(b, 0.0f);
      out = nir_vec4(b, z, z, z, nir_channel(b, stage_input(b, key, 0, uv0, dst), 3));
      break;
   }
   case MFWS_OP_PNC: {
      nir_def *a0 = nir_channel(b, stage_input(b, key, 0, uv0, dst), 3);
      nir_def *a1 = nir_channel(b, stage_input(b, key, 1, uv1, dst), 3);
      out = nir_fmul(b, col, splat(b, nir_fmul(b, a0, nir_fsub(b, one, a1))));
      break;
   }
   case MFWS_OP_BDS: {
      nir_def *a0 = nir_channel(b, stage_input(b, key, 0, uv0, dst), 3);
      out = nir_flrp(b, stage_input(b, key, 1, uv1, dst), dst, a0);
      break;
   }
   case MFWS_OP_BVC:
   case MFWS_OP_VCM: {
      nir_def *c0 = stage_input(b, key, 0, uv0, dst);
      nir_def *w = nir_fmul(b, nir_channel(b, c0, 3), nir_fmax(b, ma, nir_imm_float(b, 0.0f)));
      nir_def *x = KEY_OP(key) == MFWS_OP_BVC ? stage_input(b, key, 1, uv1, dst) : dst;
      nir_def *ok = ubo_load(b, 1, 1, nir_imm_int(b, POFF(vcm_ok)));
      nir_def *faint = nir_fmul_imm(b, KEY_OP(key) == MFWS_OP_BVC ? x : c0, 51.0 / 256.0);
      out = nir_bcsel(b, nir_ine_imm(b, ok, 0), vcm(b, POFF(vcm), x, w, true), faint);
      break;
   }
   case MFWS_OP_LRP: {
      nir_def *s0 = stage_input(b, key, 0, uv0, dst);
      nir_def *s1 = stage_input(b, key, 1, uv1, dst);
      out = nir_flrp(b, s1, s0, nir_fsat(b, nir_channel(b, col, 3)));
      break;
   }
   case MFWS_OP_ADD: {
      nir_def *s0 = stage_input(b, key, 0, uv0, dst);
      nir_def *s1 = stage_input(b, key, 1, uv1, dst);
      out = nir_fsat(b, nir_fadd(b, s1, s0));
      break;
   }
   case MFWS_OP_SPL:
   case MFWS_OP_S1A: {
      nir_def *a0 = nir_channel(b, stage_input(b, key, 0, uv0, dst), 3);
      if (KEY_OP(key) == MFWS_OP_S1A)
         a0 = nir_fsub(b, one, a0);
      out = nir_fmul(b, col, splat(b, a0));
      break;
   }
   case MFWS_OP_SDF_OUT:
      out = sdf_sample(b, key, uv0);
      break;
   case MFWS_OP_SDF_RIM: {
      nir_def *hk0 = ubo_load(b, 2, 1, nir_imm_int(b, POFF(hk)));
      const unsigned in0 = KEY_IN(key, 0);
      nir_def *u = nir_channel(b, uv0, 0), *v = nir_channel(b, uv0, 1);
      nir_def *d, *fw;
      if (in0 == MFWS_IN_REF) {
         d = nir_fsub(b, nir_fmax(b, nir_fabs(b, u), nir_fabs(b, v)), one);
         fw = nir_fadd(b, nir_fabs(b, nir_ddx(b, d)), nir_fabs(b, nir_ddy(b, d)));
      } else {
         nir_def *sd = sdf_sample(b, key, uv0);
         nir_def *su = u, *sv = v;
         if (in0 == MFWS_IN_TEX) {
            nir_def *pf = ubo_load(b, 2, 1, nir_imm_int(b, 0));
            su = nir_fmul(b, u, nir_channel(b, pf, 0));
            sv = nir_fmul(b, v, nir_channel(b, pf, 1));
         }
         fw = nir_fmul_imm(b, nir_fadd(b, nir_fadd(b, nir_fabs(b, nir_ddx(b, su)), nir_fabs(b, nir_ddy(b, su))),
                                        nir_fadd(b, nir_fabs(b, nir_ddx(b, sv)), nir_fabs(b, nir_ddy(b, sv)))),
                           0.5);
         d = nir_channel(b, sd, 0);
      }
      nir_def *cov = sdf_rim_cov(b, d, fw, nir_channel(b, hk0, 0), nir_channel(b, hk0, 1));
      nir_demote_if(b, nir_fge(b, nir_imm_float(b, 0.0f), cov));
      out = nir_fmul(b, col, splat(b, cov));
      break;
   }
   case MFWS_OP_SDF_DKF: {
      nir_def *sd = sdf_sample(b, key, uv0);
      nir_def *U0 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 0));
      nir_def *U1 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 16));
      nir_def *U2 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 32));
      nir_def *U3 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 48));
      nir_def *U4 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 64));
      nir_def *U5 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 80));
      nir_def *U6 = ubo_load(b, 4, 1, nir_imm_int(b, POFF(hk) + 96));
      nir_def *zero = nir_imm_float(b, 0.0f);
      nir_def *nx = nir_channel(b, sd, 1), *ny = nir_channel(b, sd, 2);
      nir_def *nl = nir_fsqrt(b, nir_fadd(b, nir_fmul(b, nx, nx), nir_fmul(b, ny, ny)));
      nir_def *inv = nir_bcsel(b, nir_fgt_imm(b, nl, 1e-6), nir_fdiv(b, one, nl), zero);
      nir_def *nsc = nir_bcsel(b, nir_fneu(b, nir_channel(b, U4, 2), zero), inv, one);
      nir_def *L = nir_fmul(b, nir_fsub(b, nir_fneg(b, nir_channel(b, sd, 0)), nir_channel(b, U2, 3)), nsc);
      nir_def *lit = nir_fmul(b, nir_fadd(b, nir_fmul(b, nir_channel(b, U0, 3), nx),
                                           nir_fmul(b, nir_channel(b, U1, 0), ny)), inv);
      /* sdf_diffuse_kf_highlight: band anti-aliasing width = fwidth(L) of the (normalised) distance */
      nir_def *fw = nir_fmax(b, nir_fadd(b, nir_fabs(b, nir_ddx(b, L)), nir_fabs(b, nir_ddy(b, L))),
                             nir_imm_float(b, 1e-4f));
      nir_def *soft = nir_channel(b, U2, 2);
      nir_def *h0 = dkf_band(b, L, fw, nir_channel(b, U0, 0), lit, nir_channel(b, U0, 1), soft);
      nir_def *h1 = dkf_band(b, L, fw, nir_channel(b, U1, 1), nir_fneg(b, lit), nir_channel(b, U1, 2), soft);
      nir_def *h2 = dkf_band(b, L, fw, nir_channel(b, U3, 0), lit, nir_channel(b, U3, 1), one);
      nir_def *h3 = dkf_band(b, L, fw, nir_channel(b, U3, 3), nir_fneg(b, lit), nir_channel(b, U4, 0), one);
      nir_def *hsum = nir_fadd(b, nir_fadd(b, h0, h1), nir_fadd(b, h2, h3));
      nir_demote_if(b, nir_ior(b, nir_flt_imm(b, hsum, 1e-4), nir_flt_imm(b, L, -5.0)));
      nir_def *g0 = nir_fdiv(b, h0, nir_fmax(b, nir_fsub(b, nir_fadd(b, one, nir_channel(b, U0, 2)),
                                                           nir_fmul(b, nir_channel(b, U0, 2), h0)),
                                              nir_imm_float(b, 1e-4f)));
      nir_def *g1 = nir_fdiv(b, h1, nir_fmax(b, nir_fsub(b, nir_fadd(b, one, nir_channel(b, U1, 3)),
                                                           nir_fmul(b, nir_channel(b, U1, 3), h1)),
                                              nir_imm_float(b, 1e-4f)));
      nir_def *g2 = nir_fdiv(b, h2, nir_fmax(b, nir_fsub(b, nir_fadd(b, one, nir_channel(b, U3, 2)),
                                                           nir_fmul(b, nir_channel(b, U3, 2), h2)),
                                              nir_imm_float(b, 1e-4f)));
      nir_def *g3 = nir_fdiv(b, h3, nir_fmax(b, nir_fsub(b, nir_fadd(b, one, nir_channel(b, U4, 1)),
                                                           nir_fmul(b, nir_channel(b, U4, 1), h3)),
                                              nir_imm_float(b, 1e-4f)));
      nir_def *gk = nir_fadd(b, g0, g2), *gf = nir_fadd(b, g1, g3);
      out = nir_fadd(b, nir_fmul(b, U5, gk), nir_fmul(b, U6, gf));
      break;
   }
   default:
      out = col;
      break;
   }
   return out;
}
