/* Native texture builders from graphics/compositor/mfws.c at 2bcf1b8. */
/* BGR10_XR channel at bit sh -> the stand-in's 8-bit value ((c - 384) * 255 / 510 = (c - 384) / 2), as int */
static nir_def *
xr10_u8(nir_builder *b, nir_def *w, unsigned sh)
{
   nir_def *c = nir_iand_imm(b, nir_ushr_imm(b, w, sh), 0x3ff);
   nir_def *v = nir_ushr_imm(b, nir_imax(b, nir_iadd_imm(b, c, -384), nir_imm_int(b, 0)), 1);
   return nir_umin(b, v, nir_imm_int(b, 255));
}

static nir_def *
xr10_decode(nir_builder *b, nir_def *w)
{
   const double k = 1.0 / 255.0;
   return nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 20)), k),
                   nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 10)), k),
                   nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 0)), k), nir_imm_float(b, 1.0f));
}

/* MFWS_FMT_YCC422*: texel (x, y) (already clamped) of a 4:2:2 Y'CbCr texture as RGBA, the way Apple GPUs
 * reconstruct one: its own luma, chroma linearly interpolated at the texel centre between the pixel-pair
 * sites (pair centres; an even column takes 3/4 of its pair and 1/4 of the left one, an odd column 1/4 of
 * the right one, clamped at the edges), the per-texture affine map to RGB (draw_params.ycc), saturated
 * (unorm), alpha 1. Texture filtering then runs on these RGB texels (host oracle: ycc_oracle vs M5 Max). */
static nir_def *
fetch_ycc(nir_builder *b, unsigned t, unsigned fmt, nir_def *x, nir_def *row, nir_def *w)
{
   const unsigned y_lo = fmt == MFWS_FMT_YCC422 ? 1u : 0u;   /* Cb Y0 Cr Y1 : Y0 Cb Y1 Cr */
   const unsigned cb_byte = fmt == MFWS_FMT_YCC422 ? 0u : 1u;
   nir_def *k = nir_ushr_imm(b, x, 1);
   nir_def *odd = nir_iand_imm(b, x, 1);
   nir_def *cw1 = nir_iadd_imm(b, nir_ushr_imm(b, nir_iadd_imm(b, w, 1), 1), -1);
   nir_def *kn = nir_imin(b, nir_imax(b, nir_bcsel(b, nir_ine_imm(b, odd, 0), nir_iadd_imm(b, k, 1),
                                                    nir_iadd_imm(b, k, -1)), nir_imm_int(b, 0)), cw1);
   nir_def *word = ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, k, 2)));
   nir_def *wn = ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, kn, 2)));
   nir_def *ysh = nir_iadd_imm(b, nir_ishl_imm(b, odd, 4), (int)(y_lo * 8));
   const double k8 = 1.0 / 255.0;
   nir_def *luma = nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr(b, word, ysh), 0xff)), k8);
   nir_def *cb = nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, word, cb_byte * 8), 0xff));
   nir_def *cr = nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, word, (cb_byte + 2) * 8), 0xff));
   nir_def *cbn = nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, wn, cb_byte * 8), 0xff));
   nir_def *crn = nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, wn, (cb_byte + 2) * 8), 0xff));
   cb = nir_fmul_imm(b, nir_flrp(b, cb, cbn, nir_imm_float(b, 0.25f)), k8);
   cr = nir_fmul_imm(b, nir_flrp(b, cr, crn, nir_imm_float(b, 0.25f)), k8);
   nir_def *v = nir_vec4(b, luma, cb, cr, nir_imm_float(b, 1.0f));
   nir_def *rgb[3];
   for (unsigned r = 0; r < 3; r++) {
      nir_def *m = ubo_load(b, 4, 1, nir_imm_int(b, POFF(ycc) + (int)(t * 48 + r * 16)));
      rgb[r] = nir_fsat(b, nir_fdot4(b, m, v));
   }
   return nir_vec4(b, rgb[0], rgb[1], rgb[2], nir_imm_float(b, 1.0f));
}

/* MFWS_FMT_YCC_2P: texel (x, y) (already clamped; row = y * pitch) of a 2-plane Y'CbCr texture as RGBA,
 * the way Apple GPUs reconstruct one: its own Y' (plane 0), chroma bilinear on plane 1 at the texel
 * centre - (x + 0.5) * c_width / width - 0.5 horizontally, the same vertically, each chroma sample
 * clamped to the edge (4:2:0 and 4:2:2 chroma sites at the centres of their luma blocks) - the
 * per-texture affine map to RGB, saturated, alpha 1. Filtering then runs on RGB (ycc2p_oracle). */
static nir_def *
ycc2p_chroma(nir_builder *b, unsigned t, bool ten, nir_def *aoff, nir_def *apitch, nir_def *cx, nir_def *cy)
{
   nir_def *off = nir_iadd(b, nir_iadd(b, aoff, nir_imul(b, cy, apitch)), nir_ishl_imm(b, cx, ten ? 2 : 1));
   nir_def *w = ubo_load(b, 1, 2 + t, nir_iand_imm(b, off, ~3));
   if (ten)
      return nir_vec2(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w, 6), 1023)),
                      nir_u2f32(b, nir_ushr_imm(b, w, 22)));
   nir_def *v = nir_ushr(b, w, nir_ishl_imm(b, nir_iand_imm(b, off, 3), 3));
   return nir_vec2(b, nir_u2f32(b, nir_iand_imm(b, v, 0xff)), nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, v, 8), 0xff)));
}

static nir_def *
fetch_ycc2p(nir_builder *b, unsigned t, bool ten, nir_def *x, nir_def *y, nir_def *row)
{
   /* Video range: 64..940 and 64..960 centred on 512, exactly
    * four times the codes consumed by the existing video matrix. */
   const double unit = 1.0 / (ten ? 1020.0 : 255.0);
   nir_def *loff = nir_iadd(b, row, ten ? nir_ishl_imm(b, x, 1) : x);
   nir_def *lw = ubo_load(b, 1, 2 + t, nir_iand_imm(b, loff, ~3));
   nir_def *word = nir_ushr(b, lw, nir_ishl_imm(b, nir_iand_imm(b, loff, 3), 3));
   nir_def *code = ten ? nir_iand_imm(b, nir_ushr_imm(b, word, 6), 1023) : nir_iand_imm(b, word, 255);
   nir_def *luma = nir_fmul_imm(b, nir_u2f32(b, code), unit);
   nir_def *aoff = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_off) + (int)t * 4));
   nir_def *apitch = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_pitch) + (int)t * 4));
   nir_def *cp = ubo_load(b, 4, 1, nir_imm_int(b, POFF(ycc2p) + (int)t * 16));
   nir_def *cx = nir_fadd_imm(b, nir_fmul(b, nir_fadd_imm(b, nir_u2f32(b, x), 0.5), nir_channel(b, cp, 0)), -0.5);
   nir_def *cy = nir_fadd_imm(b, nir_fmul(b, nir_fadd_imm(b, nir_u2f32(b, y), 0.5), nir_channel(b, cp, 1)), -0.5);
   nir_def *fx0 = nir_ffloor(b, cx), *fy0 = nir_ffloor(b, cy);
   nir_def *fx = nir_fsub(b, cx, fx0), *fy = nir_fsub(b, cy, fy0);
   nir_def *cmx = nir_f2i32(b, nir_channel(b, cp, 2)), *cmy = nir_f2i32(b, nir_channel(b, cp, 3));
   nir_def *x0 = nir_f2i32(b, fx0), *y0 = nir_f2i32(b, fy0);
   nir_def *zero = nir_imm_int(b, 0);
   nir_def *xa = nir_imin(b, nir_imax(b, x0, zero), cmx), *xb = nir_imin(b, nir_imax(b, nir_iadd_imm(b, x0, 1), zero), cmx);
   nir_def *ya = nir_imin(b, nir_imax(b, y0, zero), cmy), *yb = nir_imin(b, nir_imax(b, nir_iadd_imm(b, y0, 1), zero), cmy);
   nir_def *c00 = ycc2p_chroma(b, t, ten, aoff, apitch, xa, ya), *c10 = ycc2p_chroma(b, t, ten, aoff, apitch, xb, ya);
   nir_def *c01 = ycc2p_chroma(b, t, ten, aoff, apitch, xa, yb), *c11 = ycc2p_chroma(b, t, ten, aoff, apitch, xb, yb);
   nir_def *c = nir_fmul_imm(b, nir_flrp(b, nir_flrp(b, c00, c10, fx), nir_flrp(b, c01, c11, fx), fy), unit);
   nir_def *v = nir_vec4(b, luma, nir_channel(b, c, 0), nir_channel(b, c, 1), nir_imm_float(b, 1.0f));
   nir_def *rgb[3];
   for (unsigned r = 0; r < 3; r++) {
      nir_def *m = ubo_load(b, 4, 1, nir_imm_int(b, POFF(ycc) + (int)(t * 48 + r * 16)));
      rgb[r] = nir_fsat(b, nir_fdot4(b, m, v));
   }
   return nir_vec4(b, rgb[0], rgb[1], rgb[2], nir_imm_float(b, 1.0f));
}

/* a + (b - a) * u + (c - b) * v, per channel */
static nir_def *
lerp3(nir_builder *b, nir_def *const c[3], nir_def *u, nir_def *v)
{
   return nir_fadd(b, nir_fadd(b, c[0], nir_fmul(b, nir_fsub(b, c[1], c[0]), u)), nir_fmul(b, nir_fsub(b, c[2], c[1]), v));
}

/* One axis of sample_ycc2p. 's': sample position in luma texels less 0.5. Out: the first of the two luma texels
 * (both exist), the weight of the second, the first of three chroma samples (all exist), and for either texel the
 * weights of the steps from chroma sample 0 to 1 and from 1 to 2. */
static void
ycc2p_axis(nir_builder *b, nir_def *s, nir_def *size, nir_def *ratio, nir_def *cmax, nir_def **l0, nir_def **w,
           nir_def **c0, nir_def *u[2], nir_def *v[2])
{
   nir_def *zero = nir_imm_float(b, 0.0f);
   /* both texels clamp to the edge: the same as the position clamped to [0, size - 1] */
   s = nir_fmin(b, nir_fmax(b, s, zero), nir_fadd_imm(b, size, -1.0));
   nir_def *f0 = nir_fmin(b, nir_ffloor(b, s), nir_fadd_imm(b, size, -2.0));
   *w = nir_fsub(b, s, f0);
   *l0 = nir_f2i32(b, f0);
   nir_def *pa = nir_fadd_imm(b, nir_fmul(b, nir_fadd_imm(b, f0, 0.5), ratio), -0.5);
   nir_def *p[2] = { pa, nir_fadd(b, pa, ratio) };
   nir_def *cf = nir_fmax(b, nir_fmin(b, nir_ffloor(b, pa), nir_fadd_imm(b, cmax, -2.0)), zero);
   *c0 = nir_f2i32(b, cf);
   for (int k = 0; k < 2; k++) {
      nir_def *q = nir_fsub(b, nir_fmin(b, nir_fmax(b, p[k], zero), cmax), cf);   /* 0 .. 2 */
      u[k] = nir_fmin(b, q, nir_imm_float(b, 1.0f));
      v[k] = nir_fmax(b, nir_fadd_imm(b, q, -1.0), zero);
   }
}

/* A bilinear sample of a 2-plane Y'CbCr texture: exactly sample() over fetch_ycc2p() - four RGB texels, each with
 * its own luma and its own interpolated chroma, saturated, then filtered - but the four texels share their reads.
 * They need 2 x 2 luma and 3 x 3 chroma samples: five reads of two words (three at 10 bit) instead of twenty. */
static nir_def *
sample_ycc2p(nir_builder *b, unsigned t, bool ten, nir_def *s, nir_def *tt, nir_def *pf, nir_def *pi)
{
   nir_def *cp = ubo_load(b, 4, 1, nir_imm_int(b, POFF(ycc2p) + (int)t * 16));
   nir_def *aoff = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_off) + (int)t * 4));
   nir_def *apitch = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_pitch) + (int)t * 4));
   nir_def *pitch = nir_channel(b, pi, 2), *last2 = nir_channel(b, pi, 3);
   nir_def *lx, *ly, *fx, *fy, *cx, *cy, *ux[2], *vx[2], *uy[2], *vy[2];
   ycc2p_axis(b, s, nir_channel(b, pf, 2), nir_channel(b, cp, 0), nir_channel(b, cp, 2), &lx, &fx, &cx, ux, vx);
   ycc2p_axis(b, tt, nir_channel(b, pf, 3), nir_channel(b, cp, 1), nir_channel(b, cp, 3), &ly, &fy, &cy, uy, vy);

   /* the map from codes, not from 0 .. 1, to RGB: one luma factor for all three, no Cb in R, no Cr in B (ycc2p_plain) */
   nir_def *m[3];
   for (unsigned r = 0; r < 3; r++)
      m[r] = ubo_load(b, 4, 1, nir_imm_int(b, POFF(ycc) + (int)(t * 48 + r * 16)));
   const double unit = 1.0 / (ten ? 1020.0 : 255.0);
   nir_def *my = nir_fmul_imm(b, nir_channel(b, m[0], 0), unit), *mrv = nir_fmul_imm(b, nir_channel(b, m[0], 2), unit);
   nir_def *mgu = nir_fmul_imm(b, nir_channel(b, m[1], 1), unit), *mgv = nir_fmul_imm(b, nir_channel(b, m[1], 2), unit);
   nir_def *mbu = nir_fmul_imm(b, nir_channel(b, m[2], 1), unit);

   /* luma[row][column] */
   nir_def *luma[2][2];
   nir_def *lb = ten ? nir_ishl_imm(b, lx, 1) : lx;
   nir_def *lw = nir_imin(b, nir_iand_imm(b, lb, ~3), last2);
   nir_def *k0 = nir_isub(b, lb, lw), *k1 = nir_iadd_imm(b, k0, ten ? 2 : 1);
   nir_def *row = nir_iadd(b, nir_imul(b, ly, pitch), lw);
   for (int r = 0; r < 2; r++) {
      nir_def *w = ubo_load(b, 2, 2 + t, r ? nir_iadd(b, row, pitch) : row);
      for (int c = 0; c < 2; c++) {
         nir_def *k = c ? k1 : k0;
         nir_def *x = nir_bcsel(b, nir_ilt_imm(b, k, 4), nir_channel(b, w, 0), nir_channel(b, w, 1));
         x = nir_ushr(b, x, nir_iand_imm(b, nir_ishl_imm(b, k, 3), 31));
         x = ten ? nir_iand_imm(b, nir_ushr_imm(b, x, 6), 1023) : nir_iand_imm(b, x, 255);
         luma[r][c] = nir_fmul(b, nir_u2f32(b, x), my);
      }
   }

   /* chroma: three rows, each brought to the two texel columns, then to the two texel rows */
   nir_def *h[2][3];
   nir_def *cb = nir_iadd(b, nir_iadd(b, aoff, nir_imul(b, cy, apitch)), nir_ishl_imm(b, cx, ten ? 2 : 1));
   nir_def *odd = ten ? NULL : nir_ine_imm(b, nir_iand_imm(b, cb, 2), 0);
   nir_def *cw = ten ? cb : nir_iand_imm(b, cb, ~3);
   for (int r = 0; r < 3; r++) {
      nir_def *c[3];
      nir_def *w = ubo_load(b, ten ? 3 : 2, 2 + t, cw);
      if (r < 2)
         cw = nir_iadd(b, cw, apitch);
      if (ten) {
         for (int k = 0; k < 3; k++) {
            nir_def *x = nir_channel(b, w, k);
            c[k] = nir_vec2(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, x, 6), 1023)), nir_u2f32(b, nir_ushr_imm(b, x, 22)));
         }
      } else {
         nir_def *w0 = nir_channel(b, w, 0), *w1 = nir_channel(b, w, 1);
         nir_def *lo0 = nir_iand_imm(b, w0, 0xffff), *hi0 = nir_ushr_imm(b, w0, 16);
         nir_def *lo1 = nir_iand_imm(b, w1, 0xffff), *hi1 = nir_ushr_imm(b, w1, 16);
         nir_def *x[3] = { nir_bcsel(b, odd, hi0, lo0), nir_bcsel(b, odd, lo1, hi0), nir_bcsel(b, odd, hi1, lo1) };
         for (int k = 0; k < 3; k++)
            c[k] = nir_vec2(b, nir_u2f32(b, nir_iand_imm(b, x[k], 0xff)), nir_u2f32(b, nir_ushr_imm(b, x[k], 8)));
      }
      for (int k = 0; k < 2; k++)
         h[k][r] = lerp3(b, c, ux[k], vx[k]);
   }
   nir_def *line[2];
   for (int r = 0; r < 2; r++) {
      nir_def *px[2];
      for (int k = 0; k < 2; k++) {
         nir_def *c = lerp3(b, h[k], uy[r], vy[r]), *cbv = nir_channel(b, c, 0), *crv = nir_channel(b, c, 1), *rgb[3];
         rgb[0] = nir_fadd(b, nir_fmul(b, crv, mrv), nir_channel(b, m[0], 3));
         rgb[1] = nir_fadd(b, nir_fadd(b, nir_fmul(b, cbv, mgu), nir_channel(b, m[1], 3)),
                           nir_fmul(b, crv, mgv));
         rgb[2] = nir_fadd(b, nir_fmul(b, cbv, mbu), nir_channel(b, m[2], 3));
         for (unsigned i = 0; i < 3; i++)
            rgb[i] = nir_fsat(b, nir_fadd(b, rgb[i], luma[r][k]));
         px[k] = nir_vec3(b, rgb[0], rgb[1], rgb[2]);
      }
      line[r] = nir_flrp(b, px[0], px[1], fx);
   }
   nir_def *o = nir_flrp(b, line[0], line[1], fy);
   return nir_vec4(b, nir_channel(b, o, 0), nir_channel(b, o, 1), nir_channel(b, o, 2), nir_imm_float(b, 1.0f));
}

/* One texel of texture t at integer (x, y), clamped to the edge, as RGBA. base: byte offset of the image, or NULL. */
static nir_def *
fetch_at(nir_builder *b, unsigned t, unsigned fmt, nir_def *base, nir_def *x, nir_def *y, nir_def *w, nir_def *h,
         nir_def *pitch)
{
   x = nir_imin(b, nir_imax(b, x, nir_imm_int(b, 0)), nir_iadd_imm(b, w, -1));
   y = nir_imin(b, nir_imax(b, y, nir_imm_int(b, 0)), nir_iadd_imm(b, h, -1));
   nir_def *row = nir_imul(b, y, pitch);
   if (base)
      row = nir_iadd(b, row, base);
   if (mfws_fmt_ycc_planes(fmt))
      return fetch_ycc2p(b, t, fmt == MFWS_FMT_X420, x, y, row);
   if (mfws_fmt_is_ycc((int)fmt))
      return fetch_ycc(b, t, fmt, x, row, w);
   if (fmt == MFWS_FMT_BGRA8 || fmt == MFWS_FMT_RGBA8) {
      nir_def *c = nir_unpack_unorm_4x8(b, ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, x, 2))));
      if (fmt == MFWS_FMT_RGBA8)
         return c;
      /* memory is B G R A */
      return nir_vec4(b, nir_channel(b, c, 2), nir_channel(b, c, 1), nir_channel(b, c, 0), nir_channel(b, c, 3));
   }
   if (fmt == MFWS_FMT_BGR10A2) {
      nir_def *w = ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, x, 2)));
      nir_def *c[3];
      for (int i = 0; i < 3; i++)
         c[i] = nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w, 20 - 10 * i), 0x3ff)), 1.0 / 1023.0);
      return nir_vec4(b, c[0], c[1], c[2], nir_fmul_imm(b, nir_u2f32(b, nir_ushr_imm(b, w, 30)), 1.0 / 3.0));
   }
   if (fmt == MFWS_FMT_XR10)
      return xr10_decode(b, ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, x, 2))));
   if (fmt == MFWS_FMT_XR10_2P) {
      nir_def *w = ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, x, 2)));
      nir_def *aoff = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_off) + (int)t * 4));
      nir_def *apitch = ubo_load(b, 1, 1, nir_imm_int(b, POFF(alpha_pitch) + (int)t * 4));
      nir_def *boff = nir_iadd(b, nir_iadd(b, aoff, nir_imul(b, y, apitch)), x);
      nir_def *aw = ubo_load(b, 1, 2 + t, nir_iand_imm(b, boff, ~3));
      nir_def *a8 = nir_iand_imm(b, nir_ushr(b, aw, nir_ishl_imm(b, nir_iand_imm(b, boff, 3), 3)), 0xff);
      const double k = 1.0 / 255.0;
      nir_def *col = nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 20)), k),
                              nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 10)), k),
                              nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 0)), k),
                              nir_fmul_imm(b, nir_u2f32(b, a8), k));
      return nir_bcsel(b, nir_ieq_imm(b, a8, 0), nir_imm_vec4(b, 0.0f, 0.0f, 0.0f, 0.0f), col);
   }
   if (fmt == MFWS_FMT_XR10_1P) {
      nir_def *w = ubo_load(b, 1, 2 + t, nir_iadd(b, row, nir_ishl_imm(b, x, 2)));
      nir_def *r8 = xr10_u8(b, w, 20), *g8 = xr10_u8(b, w, 10), *b8 = xr10_u8(b, w, 0);
      nir_def *blk = nir_iand(b, nir_iand(b, nir_ult(b, r8, nir_imm_int(b, 4)), nir_ult(b, g8, nir_imm_int(b, 4))),
                              nir_ult(b, b8, nir_imm_int(b, 4)));
      nir_def *trans = nir_ior(b, nir_ieq_imm(b, w, 0), blk);
      const double k = 1.0 / 255.0;
      nir_def *col = nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, r8), k), nir_fmul_imm(b, nir_u2f32(b, g8), k),
                              nir_fmul_imm(b, nir_u2f32(b, b8), k), nir_imm_float(b, 1.0f));
      return nir_bcsel(b, trans, nir_imm_vec4(b, 0.0f, 0.0f, 0.0f, 0.0f), col);
   }
   if (fmt == MFWS_FMT_RGBA16U) {
      nir_def *off = nir_iadd(b, row, nir_ishl_imm(b, x, 3));
      nir_def *w0 = ubo_load(b, 1, 2 + t, off);
      nir_def *w1 = ubo_load(b, 1, 2 + t, nir_iadd_imm(b, off, 4));
      const double k = 1.0 / 255.0;
      return nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w0, 8), 0xff)), k),
                      nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w0, 24), 0xff)), k),
                      nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w1, 8), 0xff)), k),
                      nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, w1, 24), 0xff)), k));
   }
   if (fmt == MFWS_FMT_RGBA16F || fmt == MFWS_FMT_RGBA16F_RAW) {
      nir_def *off = nir_iadd(b, row, nir_ishl_imm(b, x, 3));
      nir_def *lo = nir_unpack_half_2x16(b, ubo_load(b, 1, 2 + t, off));
      nir_def *hi = nir_unpack_half_2x16(b, ubo_load(b, 1, 2 + t, nir_iadd_imm(b, off, 4)));
      if (fmt == MFWS_FMT_RGBA16F_RAW)
         return nir_vec4(b, nir_channel(b, lo, 0), nir_channel(b, lo, 1),
                         nir_channel(b, hi, 0), nir_channel(b, hi, 1));
      /* WindowServer stores extended sRGB (already gamma-encoded) in RGBA16F;
       * clamp straight to [0,1] without applying lin_to_srgb8 (which caused a
       * compounding v^(1/2.4) washout feedback loop on pf=115 swapchains). */
      return nir_vec4(b, nir_fsat(b, nir_channel(b, lo, 0)), nir_fsat(b, nir_channel(b, lo, 1)),
                      nir_fsat(b, nir_channel(b, hi, 0)), nir_fsat(b, nir_channel(b, hi, 1)));
   }
   const unsigned bpp = fmt == MFWS_FMT_RG8 ? 2 : 1;
   nir_def *off = nir_iadd(b, row, bpp == 2 ? nir_ishl_imm(b, x, 1) : x);
   nir_def *word = ubo_load(b, 1, 2 + t, nir_iand_imm(b, off, ~3));
   nir_def *sh = nir_ishl_imm(b, nir_iand_imm(b, off, 3), 3);
   nir_def *bits = nir_ushr(b, word, sh);
   nir_def *v = nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, bits, 0xff)), 1.0 / 255.0);
   if (bpp == 1)
      return nir_vec4(b, v, v, v, v);
   nir_def *a = nir_fmul_imm(b, nir_u2f32(b, nir_iand_imm(b, nir_ushr_imm(b, bits, 8), 0xff)), 1.0 / 255.0);
   return nir_vec4(b, v, v, v, a);
}

static nir_def *
fetch(nir_builder *b, unsigned t, unsigned fmt, nir_def *x, nir_def *y, nir_def *w, nir_def *h, nir_def *pitch)
{
   return fetch_at(b, t, fmt, NULL, x, y, w, h, pitch);
}

/* The bilinear sample around texel position (s, tt) */
static nir_def *
bilinear(nir_builder *b, unsigned t, unsigned fmt, nir_def *base, nir_def *s, nir_def *tt, nir_def *w, nir_def *h,
         nir_def *pitch)
{
   nir_def *fs0 = nir_ffloor(b, s), *ft0 = nir_ffloor(b, tt);
   nir_def *fx = nir_fsub(b, s, fs0), *fy = nir_fsub(b, tt, ft0);
   nir_def *x0 = nir_f2i32(b, fs0), *y0 = nir_f2i32(b, ft0);
   nir_def *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   nir_def *c00 = fetch_at(b, t, fmt, base, x0, y0, w, h, pitch);
   nir_def *c10 = fetch_at(b, t, fmt, base, x1, y0, w, h, pitch);
   nir_def *c01 = fetch_at(b, t, fmt, base, x0, y1, w, h, pitch);
   nir_def *c11 = fetch_at(b, t, fmt, base, x1, y1, w, h, pitch);
   nir_def *top = nir_flrp(b, c00, c10, fx);
   nir_def *bot = nir_flrp(b, c01, c11, fx);
   return nir_flrp(b, top, bot, fy);
}

static nir_def *
sample(nir_builder *b, unsigned t, unsigned fmt, bool linear, nir_def *uv)
{
   nir_def *pf = ubo_load(b, 4, 1, nir_imm_int(b, (int)(t * 32)));
   nir_def *pi = ubo_load(b, 4, 1, nir_imm_int(b, (int)(t * 32 + 16)));
   nir_def *w = nir_channel(b, pi, 0), *h = nir_channel(b, pi, 1), *pitch = nir_channel(b, pi, 2);
   nir_def *s = nir_fmul(b, nir_channel(b, uv, 0), nir_channel(b, pf, 0));
   nir_def *tt = nir_fmul(b, nir_channel(b, uv, 1), nir_channel(b, pf, 1));
   if (!linear)
      return fetch(b, t, fmt, nir_f2i32(b, nir_ffloor(b, s)), nir_f2i32(b, nir_ffloor(b, tt)), w, h, pitch);
   s = nir_fadd_imm(b, s, -0.5);
   tt = nir_fadd_imm(b, tt, -0.5);
   if (mfws_fmt_ycc_planes(fmt) && !g_ycc_texels)
      return sample_ycc2p(b, t, fmt == MFWS_FMT_X420, s, tt, pf, pi);
   nir_def *c = bilinear(b, t, fmt, NULL, s, tt, w, h, pitch);
   if (!g_next[t])
      return c;
   /* trilinear: its texture coordinates are normalized, so they fit every level */
   nir_def *next = ubo_load(b, 4, 1, nir_imm_int(b, POFF(next) + (int)t * 16));
   nir_def *mix = ubo_load(b, 1, 1, nir_imm_int(b, POFF(next_mix) + (int)t * 4));
   nir_def *nw = nir_channel(b, next, 0), *nh = nir_channel(b, next, 1);
   nir_def *ns = nir_fadd_imm(b, nir_fmul(b, nir_channel(b, uv, 0), nir_i2f32(b, nw)), -0.5);
   nir_def *nt = nir_fadd_imm(b, nir_fmul(b, nir_channel(b, uv, 1), nir_i2f32(b, nh)), -0.5);
   return nir_flrp(b, c, bilinear(b, t, fmt, nir_channel(b, next, 3), ns, nt, nw, nh, nir_channel(b, next, 2)), mix);
}

/* V3D samples tiled 2D textures. Convert coordinates to the copied
 * subrectangle before sampling. The 1/512 texel shift gives the same
 * subtexel rounding as the AIR sampler in mfcs.c. */
static nir_def *
blur_sample(nir_builder *b, uint64_t key, nir_def *uv)
{
   if (!KEY_BLUR_TMU(key))
      return sample(b, 0, KEY_FMT(key, 0), KEY_LIN(key, 0), uv);
   nir_def *scale = ubo_load(b, 2, 1, nir_imm_int(b, 0));
   nir_def *crop = ubo_load(b, 4, 1, nir_imm_int(b, POFF(blur_crop)));
   nir_def *xy = nir_fsub(b, nir_fmul(b, uv, scale), nir_channels(b, crop, 3));
   xy = nir_fmul(b, nir_fadd_imm(b, xy, 1.0 / 512.0), nir_channels(b, crop, 12));
   nir_tex_instr *t = nir_tex_instr_create(b->shader, 2);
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

static nir_def *
fetch_zero(nir_builder *b, unsigned t, unsigned fmt, nir_def *x, nir_def *y, nir_def *w, nir_def *h, nir_def *pitch)
{
   nir_def *oob = nir_ior(b, nir_ior(b, nir_ilt_imm(b, x, 0), nir_ige(b, x, w)),
                          nir_ior(b, nir_ilt_imm(b, y, 0), nir_ige(b, y, h)));
   return nir_bcsel(b, oob, nir_imm_vec4(b, 0.0f, 0.0f, 0.0f, 0.0f), fetch(b, t, fmt, x, y, w, h, pitch));
}

/* rv_cs_bilinear: zero-outside bilinear fetch at unnormalized texel coordinates (s, tt) */
static nir_def *
cs_bilinear(nir_builder *b, unsigned t, unsigned fmt, nir_def *s, nir_def *tt, nir_def *w, nir_def *h, nir_def *pitch)
{
   s = nir_fadd_imm(b, s, -0.5);
   tt = nir_fadd_imm(b, tt, -0.5);
   nir_def *fs0 = nir_ffloor(b, s), *ft0 = nir_ffloor(b, tt);
   nir_def *fx = nir_fsub(b, s, fs0), *fy = nir_fsub(b, tt, ft0);
   nir_def *x0 = nir_f2i32(b, fs0), *y0 = nir_f2i32(b, ft0);
   nir_def *x1 = nir_iadd_imm(b, x0, 1), *y1 = nir_iadd_imm(b, y0, 1);
   nir_def *c00 = fetch_zero(b, t, fmt, x0, y0, w, h, pitch);
   nir_def *c10 = fetch_zero(b, t, fmt, x1, y0, w, h, pitch);
   nir_def *c01 = fetch_zero(b, t, fmt, x0, y1, w, h, pitch);
   nir_def *c11 = fetch_zero(b, t, fmt, x1, y1, w, h, pitch);
   nir_def *top = nir_flrp(b, c00, c10, fx);
   nir_def *bot = nir_flrp(b, c01, c11, fx);
   return nir_flrp(b, top, bot, fy);
}

static nir_def *
tlb_dst(nir_builder *b, bool xr10, bool f16, bool xr2p, bool xr1p, bool raw_out)
{
   if (xr2p) {
      nir_def *w = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = 0);
      nir_def *a8 = nir_iand_imm(b, nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 1), .base = 0, .component = 0),
                                 0xff);
      const double k = 1.0 / 255.0;
      nir_def *col = nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 20)), k),
                              nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 10)), k),
                              nir_fmul_imm(b, nir_u2f32(b, xr10_u8(b, w, 0)), k),
                              nir_fmul_imm(b, nir_u2f32(b, a8), k));
      return nir_bcsel(b, nir_ieq_imm(b, a8, 0), nir_imm_vec4(b, 0.0f, 0.0f, 0.0f, 0.0f), col);
   }
   if (xr1p) {
      nir_def *w = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = 0);
      nir_def *r8 = xr10_u8(b, w, 20), *g8 = xr10_u8(b, w, 10), *b8 = xr10_u8(b, w, 0);
      nir_def *dark = nir_ior(b, nir_ieq_imm(b, w, 0),
                              nir_iand(b, nir_iand(b, nir_ult_imm(b, r8, 4), nir_ult_imm(b, g8, 4)),
                                       nir_ult_imm(b, b8, 4)));
      const double k = 1.0 / 255.0;
      nir_def *col = nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, r8), k),
                              nir_fmul_imm(b, nir_u2f32(b, g8), k),
                              nir_fmul_imm(b, nir_u2f32(b, b8), k), nir_imm_float(b, 1.0f));
      return nir_bcsel(b, dark, nir_imm_vec4(b, 0.0f, 0.0f, 0.0f, 0.0f), col);
   }
   if (xr10)
      return xr10_decode(b, nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = 0));
   nir_def *c[4];
   for (int i = 0; i < 4; i++)
      c[i] = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = i);
   if (f16 && !raw_out)
      return nir_vec4(b, nir_fsat(b, c[0]), nir_fsat(b, c[1]), nir_fsat(b, c[2]), nir_fsat(b, c[3]));
   return nir_vec(b, c, 4);
}

/* rv_vblur_box: box average from the RGBA32F summed-area table in UBO 2 (tex[0]).
 * dp->tex[0].w/h hold satW/satH; dp->tex[0].pitch is (satW + 1) * 16. */
static nir_def *
vblur_box(nir_builder *b, nir_def *u, nir_def *v, nir_def *r)
{
   nir_def *pf = ubo_load(b, 4, 1, nir_imm_int(b, 0));
   nir_def *pi = ubo_load(b, 4, 1, nir_imm_int(b, 16));
   nir_def *w = nir_channel(b, pi, 0), *h = nir_channel(b, pi, 1), *pitch = nir_channel(b, pi, 2);
   nir_def *x = nir_fmul(b, u, nir_channel(b, pf, 0));
   nir_def *y = nir_fmul(b, v, nir_channel(b, pf, 1));
   nir_def *rp = nir_bcsel(b, nir_flt_imm(b, r, 2.0), nir_fadd_imm(b, nir_fmul_imm(b, r, 0.5), 1.0), r);
   nir_def *hw = nir_bcsel(b, nir_fge(b, nir_imm_float(b, 1.0f), rp), nir_imm_float(b, 0.5f),
                           nir_fmul_imm(b, rp, 1.5));
   nir_def *x0 = nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_fsub(b, x, hw), 0.5)));
   nir_def *x1 = nir_imax(b, x0, nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_fadd(b, x, hw), -0.5))));
   nir_def *y0 = nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_fsub(b, y, hw), 0.5)));
   nir_def *y1 = nir_imax(b, y0, nir_f2i32(b, nir_ffloor(b, nir_fadd_imm(b, nir_fadd(b, y, hw), -0.5))));
   nir_def *wm1 = nir_iadd_imm(b, w, -1), *hm1 = nir_iadd_imm(b, h, -1), *z = nir_imm_int(b, 0);
   x0 = nir_imin(b, nir_imax(b, x0, z), wm1);
   x1 = nir_imin(b, nir_imax(b, x1, z), wm1);
   y0 = nir_imin(b, nir_imax(b, y0, z), hm1);
   y1 = nir_imin(b, nir_imax(b, y1, z), hm1);
   nir_def *row0 = nir_imul(b, y0, pitch);
   nir_def *row1 = nir_imul(b, nir_iadd_imm(b, y1, 1), pitch);
   nir_def *col0 = nir_ishl_imm(b, x0, 4);
   nir_def *col1 = nir_ishl_imm(b, nir_iadd_imm(b, x1, 1), 4);
   nir_def *sa = ubo_load(b, 4, 2, nir_iadd(b, row0, col0));
   nir_def *sb = ubo_load(b, 4, 2, nir_iadd(b, row0, col1));
   nir_def *sc = ubo_load(b, 4, 2, nir_iadd(b, row1, col0));
   nir_def *sd = ubo_load(b, 4, 2, nir_iadd(b, row1, col1));
   nir_def *cnt = nir_imul(b, nir_iadd_imm(b, nir_isub(b, x1, x0), 1), nir_iadd_imm(b, nir_isub(b, y1, y0), 1));
   nir_def *sum = nir_fadd(b, nir_fsub(b, nir_fsub(b, sd, sb), sc), sa);
   return nir_fdiv(b, sum, nir_i2f32(b, cnt));
}
