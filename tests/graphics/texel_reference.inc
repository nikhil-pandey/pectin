/* Original memory texture lowering from graphics/compiler/mfcs.c at 5a0441a.
 * Sampling parity also uses these helpers. */
static bool
fmt_is_subsampled(const struct fmt_desc *f)
{
   return f && f->subsampled;
}

static nir_def *
unorm8(nir_builder *b, nir_def *w, unsigned byte)
{
   return nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, w, byte * 8, 8)), 1.0 / 255.0);
}

static nir_def *
mip_param(nir_builder *b, const struct lower_ctx *lc, unsigned t, nir_def *lod)
{
   if (lc->ubo && lc->mip_used && lod && !def_is_const_zero(lod) && t < MFCS_MAX_TEXTURES) {
      nir_def *cl = nir_umin(b, lod, nir_imm_int(b, MFCS_MAX_LEVELS - 1));
      nir_def *off = nir_iadd_imm(b, nir_ishl_imm(b, cl, 4), (int)rp_mip_slot(lc, t));
      return nir_load_ubo(b, 4, 32, nir_imm_int(b, MFCS_PARAM_UBO), off, .align_mul = 16, .align_offset = 0,
                          .range_base = 0, .range = ~0u);
   }
   if (lc->ubo || !lod || def_is_const_zero(lod)) {
      nir_def *p3 = param(b, PARAM_TEX + 16 * (lc->tex_param_base + t), 3);
      return nir_vec4(b, nir_channel(b, p3, 0), nir_channel(b, p3, 1), nir_channel(b, p3, 2), nir_imm_int(b, 0));
   }
   nir_def *cl = nir_umin(b, lod, nir_imm_int(b, MFCS_MAX_LEVELS - 1));
   nir_def *off = nir_iadd_imm(b, nir_ishl_imm(b, cl, 4), (int)(CS_PARAM_TEX_MIP + t * MFCS_MAX_LEVELS * 16));
   return nir_load_ubo(b, 4, 32, nir_imm_int(b, MFCS_PARAM_UBO), off, .align_mul = 16, .align_offset = 0,
                       .range_base = 0, .range = ~0u);
}

/* One texel (integer coordinates already inside the texture) as vec4 float. */
static nir_def *fetch_at(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t,
                         nir_def *x, nir_def *y, nir_def *w, nir_def *pitch, nir_def *base_off);

/* GBGR422 / BGRG422 texel (x, y) as Metal returns it (measured on Apple GPUs, r2/host/g422_probe):
 * (Cr, Y', Cb, 1), Y' of the pixel, chroma reconstructed linearly at chroma coordinate
 * (x + 0.5) / 2 - 0.5 clamped to the edge pairs: 3/4 of the pixel's pair + 1/4 of the left
 * (even x) or right (odd x) pair. No colour conversion (the shader does it). */
static nir_def *
fetch_422(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *x, nir_def *y,
          nir_def *w, nir_def *pitch, nir_def *base_off)
{
   nir_def *row = nir_imul(b, y, pitch);
   if (base_off && !def_is_const_zero(base_off))
      row = nir_iadd(b, base_off, row);
   nir_def *pair = nir_ushr_imm(b, x, 1);
   nir_def *odd = nir_ieq_imm(b, nir_iand_imm(b, x, 1), 1);
   nir_def *last = nir_ushr_imm(b, nir_iadd_imm(b, w, -1), 1);   /* last pair (w >= 1) */
   nir_def *npair = nir_bcsel(b, odd, nir_umin(b, nir_iadd_imm(b, pair, 1), last),
                              nir_bcsel(b, nir_ieq_imm(b, pair, 0), pair, nir_iadd_imm(b, pair, -1)));
   nir_def *w0 = tex_mem_load(b, lc, 1, t, nir_iadd(b, row, nir_ishl_imm(b, pair, 2)), 4);
   nir_def *w1 = tex_mem_load(b, lc, 1, t, nir_iadd(b, row, nir_ishl_imm(b, npair, 2)), 4);
   const bool g = f->id == F_GBGR422;
   const unsigned ycb = g ? 1 : 0, ycr = g ? 3 : 2, y0 = g ? 0 : 1, y1 = g ? 2 : 3;
   nir_def *yv = nir_bcsel(b, odd, unorm8(b, w0, y1), unorm8(b, w0, y0));
   nir_def *cb = nir_flrp(b, unorm8(b, w0, ycb), unorm8(b, w1, ycb), nir_imm_float(b, 0.25f));
   nir_def *cr = nir_flrp(b, unorm8(b, w0, ycr), unorm8(b, w1, ycr), nir_imm_float(b, 0.25f));
   return nir_vec4(b, cr, yv, cb, nir_imm_float(b, 1.0f));
}

/* RGB10_420_2P texel (x, y) as Metal returns it (measured on an Apple GPU): (Cr, Y', Cb, 1), the upper 10 bits of
 * each 16, chroma linear at ((x, y) + 0.5) / 2 - 0.5 clamped to the edge. */
static nir_def *
fetch_x420(nir_builder *b, const struct lower_ctx *lc, unsigned t, nir_def *x, nir_def *y, nir_def *pitch)
{
   nir_def *addr = nir_iadd(b, nir_imul(b, y, pitch), nir_ishl_imm(b, x, 1));
   nir_def *luma = nir_ushr(b, tex_mem_load(b, lc, 1, t, nir_iand_imm(b, addr, ~3), 4),
                            nir_ishl_imm(b, nir_iand_imm(b, addr, 2), 3));
   nir_def *plane = mip_param(b, lc, t, nir_imm_int(b, 1));
   nir_def *at[2][2];   /* column, row: the sample over the pixel, its neighbour on the pixel's side */
   for (int i = 0; i < 2; i++) {
      nir_def *p = i ? y : x, *c = nir_ushr_imm(b, p, 1);
      nir_def *next = nir_iadd(b, c, nir_iadd_imm(b, nir_ishl_imm(b, nir_iand_imm(b, p, 1), 1), -1));
      nir_def *last = nir_iadd_imm(b, nir_channel(b, plane, i), -1);
      at[i][0] = nir_imin(b, c, last);
      at[i][1] = nir_imax(b, nir_imin(b, next, last), nir_imm_int(b, 0));
   }
   nir_def *sum[2] = { nir_imm_int(b, 0), nir_imm_int(b, 0) };
   for (int j = 0; j < 2; j++) {
      nir_def *row = nir_iadd(b, nir_channel(b, plane, 3), nir_imul(b, at[1][j], nir_channel(b, plane, 2)));
      for (int i = 0; i < 2; i++) {
         nir_def *w = tex_mem_load(b, lc, 1, t, nir_iadd(b, row, nir_ishl_imm(b, at[0][i], 2)), 4);
         for (int k = 0; k < 2; k++)
            sum[k] = nir_iadd(b, sum[k], nir_imul_imm(b, nir_ubitfield_extract_imm(b, w, 16 * k + 6, 10), (i ? 1 : 3) * (j ? 1 : 3)));
      }
   }
   return nir_vec4(b, nir_fmul_imm(b, nir_u2f32(b, sum[1]), 1.0 / (16 * 1023)),
                   nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, luma, 6, 10)), 1.0 / 1023),
                   nir_fmul_imm(b, nir_u2f32(b, sum[0]), 1.0 / (16 * 1023)), nir_imm_float(b, 1.0f));
}

/* Byte offset of pixel (x, y) in a UIF image with one byte per pixel (v3d_get_uif_pixel_offset in Mesa's v3d_tiling.c) */
static nir_def *
uif_s8_offset(nir_builder *b, nir_def *x, nir_def *y, nir_def *layout)
{
   nir_def *rows = nir_iand_imm(b, layout, 0x7fffffff), *xor = nir_ushr_imm(b, layout, 31);
   nir_def *bx = nir_ushr_imm(b, x, 4), *by = nir_ushr_imm(b, y, 4), *column = nir_ushr_imm(b, bx, 2);
   by = nir_ixor(b, by, nir_ishl_imm(b, nir_iand(b, nir_iand_imm(b, column, 1), xor), 4));
   nir_def *block = nir_iadd(b, nir_imul(b, column, nir_ishl_imm(b, nir_iadd_imm(b, rows, -1), 2)),
                             nir_iadd(b, bx, nir_ishl_imm(b, by, 2)));
   nir_def *utile = nir_ior(b, nir_ishl_imm(b, nir_iand_imm(b, y, 8), 4), nir_ishl_imm(b, nir_iand_imm(b, x, 8), 3));
   nir_def *in_utile = nir_ior(b, nir_ishl_imm(b, nir_iand_imm(b, y, 7), 3), nir_iand_imm(b, x, 7));
   return nir_iadd(b, nir_ishl_imm(b, block, 8), nir_ior(b, utile, in_utile));
}

static nir_def *
fetch_at(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t, nir_def *x, nir_def *y,
         nir_def *w_tex, nir_def *pitch, nir_def *base_off)
{
   if (f->id == F_X420)
      return fetch_x420(b, lc, t, x, y, pitch);
   if (fmt_is_subsampled(f))
      return fetch_422(b, lc, f, t, x, y, w_tex, pitch, base_off);
   const bool bc = f->id == F_BC;
   nir_def *tx = nir_iand_imm(b, x, 3), *ty = nir_iand_imm(b, y, 3);
   if (bc) {
      x = nir_ushr_imm(b, x, 2);
      y = nir_ushr_imm(b, y, 2);
   }
   nir_def *addr = f->id == F_S8 ? uif_s8_offset(b, x, y, pitch)
                                 : nir_iadd(b, nir_imul(b, y, pitch), nir_imul_imm(b, x, f->bpp));
   if (base_off && !def_is_const_zero(base_off))
      addr = nir_iadd(b, base_off, addr);
   nir_def *zero = nir_imm_float(b, 0.0f), *one = nir_imm_float(b, 1.0f);
   nir_def *w = NULL, *v2 = NULL, *v4 = NULL;
   if (f->bpp <= 4) {
      nir_def *aligned = f->bpp == 4 ? addr : nir_iand_imm(b, addr, ~3);
      w = tex_mem_load(b, lc, 1, t, aligned, 4);
      if (f->bpp < 4)
         w = nir_ushr(b, w, nir_imul_imm(b, nir_iand_imm(b, addr, 3), 8));
   } else if (f->bpp == 8) {
      v2 = tex_mem_load(b, lc, 2, t, addr, 8);
   } else {
      v4 = tex_mem_load(b, lc, 4, t, addr, 16);
   }
   nir_def *r;
   switch (f->id) {
   case F_RGBA8:
      r = nir_unpack_unorm_4x8(b, w);
      break;
   case F_BGRA8: {
      nir_def *c = nir_unpack_unorm_4x8(b, w);
      r = nir_vec4(b, nir_channel(b, c, 2), nir_channel(b, c, 1), nir_channel(b, c, 0), nir_channel(b, c, 3));
      break;
   }
   case F_R8:
      r = nir_vec4(b, unorm8(b, w, 0), zero, zero, one);
      break;
   case F_A8:
      r = nir_vec4(b, zero, zero, zero, unorm8(b, w, 0));
      break;
   case F_RG8:
      r = nir_vec4(b, unorm8(b, w, 0), unorm8(b, w, 1), zero, one);
      break;
   case F_RGBA16F: {
      nir_def *lo = nir_unpack_half_2x16(b, nir_channel(b, v2, 0));
      nir_def *hi = nir_unpack_half_2x16(b, nir_channel(b, v2, 1));
      r = nir_vec4(b, nir_channel(b, lo, 0), nir_channel(b, lo, 1), nir_channel(b, hi, 0), nir_channel(b, hi, 1));
      break;
   }
   case F_RG16UI:
      r = nir_vec4(b, nir_iand_imm(b, w, 65535), nir_ushr_imm(b, w, 16),
                   nir_imm_int(b, 0), nir_imm_int(b, 1));
      break;
   case F_R32UI:
      r = nir_vec4(b, w, nir_imm_int(b, 0), nir_imm_int(b, 0), nir_imm_int(b, 1));
      break;
   case F_S8:
      r = nir_vec4(b, nir_iand_imm(b, w, 255), nir_imm_int(b, 0), nir_imm_int(b, 0), nir_imm_int(b, 1));
      break;
   case F_RGB10A2UI:
      r = nir_vec4(b, nir_ubitfield_extract_imm(b, w, 0, 10), nir_ubitfield_extract_imm(b, w, 10, 10),
                   nir_ubitfield_extract_imm(b, w, 20, 10), nir_ushr_imm(b, w, 30));
      break;
   case F_INT: {
      nir_def *c[4] = { nir_imm_int(b, 0), nir_imm_int(b, 0), nir_imm_int(b, 0), nir_imm_int(b, 1) };
      for (unsigned i = 0; i < f->nc; i++) {
         nir_def *word = v4 ? nir_channel(b, v4, i * f->bits / 32) : v2 ? nir_channel(b, v2, i * f->bits / 32) : w;
         const unsigned at = i * f->bits % 32;
         c[i] = f->bits == 32 ? word
              : f->sgn ? nir_ibitfield_extract(b, word, nir_imm_int(b, at), nir_imm_int(b, f->bits)) : nir_ubitfield_extract_imm(b, word, at, f->bits);
      }
      r = nir_vec(b, c, 4);
      break;
   }
   case F_RG16F: {
      nir_def *c = nir_unpack_half_2x16(b, w);
      r = nir_vec4(b, nir_channel(b, c, 0), nir_channel(b, c, 1), zero, one);
      break;
   }
   case F_R16F:
      r = nir_vec4(b, nir_channel(b, nir_unpack_half_2x16(b, w), 0), zero, zero, one);
      break;
   case F_RGBA32F:
      r = v4;
      break;
   case F_RG32F:
      r = nir_vec4(b, nir_channel(b, v2, 0), nir_channel(b, v2, 1), zero, one);
      break;
   case F_R32F:
      r = nir_vec4(b, w, zero, zero, one);
      break;
   case F_RGBA16UN: {
      nir_def *lo = nir_unpack_unorm_2x16(b, nir_channel(b, v2, 0));
      nir_def *hi = nir_unpack_unorm_2x16(b, nir_channel(b, v2, 1));
      r = nir_vec4(b, nir_channel(b, lo, 0), nir_channel(b, lo, 1), nir_channel(b, hi, 0), nir_channel(b, hi, 1));
      break;
   }
   case F_RG16UN: {
      nir_def *c = nir_unpack_unorm_2x16(b, w);
      r = nir_vec4(b, nir_channel(b, c, 0), nir_channel(b, c, 1), zero, one);
      break;
   }
   case F_R16UN:
      r = nir_vec4(b, nir_channel(b, nir_unpack_unorm_2x16(b, w), 0), zero, zero, one);
      break;
   case F_D32F:   /* depth textures read as (d, d, d, 1) (Apple GPUs; depth2d takes d) */
      r = nir_vec4(b, w, w, w, one);
      break;
   case F_D16: {
      nir_def *d = nir_channel(b, nir_unpack_unorm_2x16(b, w), 0);
      r = nir_vec4(b, d, d, d, one);
      break;
   }
   case F_RGB10A2: {
      nir_def *c[4];
      for (unsigned i = 0; i < 3; i++)
         c[f->mtl == 94 ? 2 - i : i] =
            nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, w, i * 10, 10)), 1.0 / 1023.0);
      c[3] = nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, w, 30, 2)), 1.0 / 3.0);
      r = nir_vec(b, c, 4);
      break;
   }
   case F_SNORM: {
      nir_def *c[4] = { zero, zero, zero, one };
      const int max = (1 << (f->bits - 1)) - 1;
      for (unsigned i = 0; i < f->nc; i++) {
         nir_def *word = v2 ? nir_channel(b, v2, i * f->bits / 32) : w;
         c[i] = nir_ibitfield_extract(b, word, nir_imm_int(b, i * f->bits % 32), nir_imm_int(b, f->bits));
         c[i] = nir_fmul_imm(b, nir_i2f32(b, nir_imax(b, c[i], nir_imm_int(b, -max))), 1.0 / max);
      }
      r = nir_vec(b, c, 4);
      break;
   }
   case F_PACKED16: {
      nir_def *c[4] = { zero, zero, zero, one };
      for (unsigned i = 0; i < 4; i++) {
         const uint8_t *at = f->packed[i];
         if (at[1])
            c[i] = nir_fmul_imm(b, nir_u2f32(b, nir_ubitfield_extract_imm(b, w, at[0], at[1])), 1.0 / ((1 << at[1]) - 1));
      }
      r = nir_vec(b, c, 4);
      break;
   }
   case F_BC:
      r = mf_bc_texel(b, f->nc, f->sgn, v4 ? v4 : v2, tx, ty);
      break;
   case F_RGB9E5: {
      nir_def *c = nir_format_unpack_r9g9b9e5(b, w);
      r = nir_vec4(b, nir_channel(b, c, 0), nir_channel(b, c, 1), nir_channel(b, c, 2), one);
      break;
   }
   case F_RG11B10F: {
      nir_def *c = nir_format_unpack_11f11f10f(b, w);
      r = nir_vec4(b, nir_channel(b, c, 0), nir_channel(b, c, 1), nir_channel(b, c, 2), one);
      break;
   }
   default:
      r = nir_imm_vec4(b, 0, 0, 0, 0);
      break;
   }
   if (f->srgb) {
      nir_def *rgb = nir_format_srgb_to_linear(b, nir_trim_vector(b, r, 3));
      r = nir_vec4(b, nir_channel(b, rgb, 0), nir_channel(b, rgb, 1), nir_channel(b, rgb, 2), nir_channel(b, r, 3));
   }
   return r;
}

/* Images of texture slot 't': at level 0 (params) and at level 'lod' (a 3D texture halves its
 * depth per level, arrays and cubes keep their count). Render stages: from the mip table. */
static nir_def *
tex_layers(nir_builder *b, const struct lower_ctx *lc, unsigned t, bool is_3d, nir_def *lod)
{
   nir_def *n = lc->ubo ? nir_channel(b, param(b, PARAM_TEX + 16 * (lc->tex_param_base + t), 4), 3)
                        : param(b, CS_PARAM_TEX_LAYERS + 16 * t, 1);
   n = nir_umax(b, n, nir_imm_int(b, 1));
   if (is_3d && lod && lc->ubo && lc->mip_used && !def_is_const_zero(lod) && t < MFCS_MAX_TEXTURES) {
      nir_def *maxl = param(b, rp_mip_slot(lc, t) + 15 * 16, 1);
      nir_def *cl = nir_umin(b, nir_umin(b, lod, maxl), nir_imm_int(b, MFCS_MAX_LEVELS - 1));
      n = nir_umax(b, nir_ushr(b, n, cl), nir_imm_int(b, 1));
   } else if (is_3d && lod && !lc->ubo && !def_is_const_zero(lod)) {
      /* the level mip_param reads: lod clamped to the texture's last level */
      nir_def *maxl = nir_channel(b, param(b, PARAM_TEX + 16 * t, 4), 3);
      nir_def *cl = nir_umin(b, nir_umin(b, lod, maxl), nir_imm_int(b, MFCS_MAX_LEVELS - 1));
      n = nir_umax(b, nir_ushr(b, n, cl), nir_imm_int(b, 1));
   }
   return n;
}

/* byte offset of image 'layer' of a level (h rows of 'pitch' bytes each) */
static nir_def *
layer_off(nir_builder *b, const struct fmt_desc *f, nir_def *base_off, nir_def *layer, nir_def *h, nir_def *pitch)
{
   if (!layer)
      return base_off;
   if (f->id == F_BC)
      h = nir_ushr_imm(b, nir_iadd_imm(b, h, 3), 2);
   return nir_iadd(b, base_off, nir_imul(b, layer, nir_imul(b, h, pitch)));
}

static void
store_texel_at(nir_builder *b, const struct fmt_desc *f, nir_def *idx, nir_def *addr, nir_def *val)
{
   if (f->srgb) {
      nir_def *rgb = nir_format_linear_to_srgb(b, nir_fsat(b, nir_trim_vector(b, val, 3)));
      val = nir_vec4(b, nir_channel(b, rgb, 0), nir_channel(b, rgb, 1), nir_channel(b, rgb, 2), nir_channel(b, val, 3));
   }
   nir_def *c[4] = { nir_channel(b, val, 0), nir_channel(b, val, 1), nir_channel(b, val, 2), nir_channel(b, val, 3) };
   switch (f->id) {
   case F_RGBA8:
      nir_store_ssbo(b, nir_pack_unorm_4x8(b, val), idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_BGRA8:
      nir_store_ssbo(b, nir_pack_unorm_4x8(b, nir_vec4(b, c[2], c[1], c[0], c[3])), idx, addr, .align_mul = 4,
                     .write_mask = 1);
      break;
   case F_RGBA16F:
      nir_store_ssbo(b, nir_vec2(b, nir_pack_half_2x16_split(b, c[0], c[1]), nir_pack_half_2x16_split(b, c[2], c[3])),
                     idx, addr, .align_mul = 8, .write_mask = 3);
      break;
   case F_RG16F:
      nir_store_ssbo(b, nir_pack_half_2x16_split(b, c[0], c[1]), idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_R16F:
      nir_store_ssbo(b, nir_u2u16(b, nir_pack_half_2x16_split(b, c[0], nir_imm_float(b, 0))), idx, addr,
                     .align_mul = 2, .write_mask = 1);
      break;
   case F_RGBA32F:
      nir_store_ssbo(b, val, idx, addr, .align_mul = 16, .write_mask = 0xf);
      break;
   case F_RG32F:
      nir_store_ssbo(b, nir_vec2(b, c[0], c[1]), idx, addr, .align_mul = 8, .write_mask = 3);
      break;
   case F_RGB10A2UI: {
      nir_def *word = nir_ishl_imm(b, nir_umin_imm(b, c[3], 3), 30);
      for (unsigned i = 0; i < 3; i++)
         word = nir_ior(b, word, nir_ishl_imm(b, nir_umin_imm(b, c[i], 1023), 10 * i));
      nir_store_ssbo(b, word, idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   }
   case F_RG16UI: {
      nir_def *rg = nir_ior(b, nir_umin(b, c[0], nir_imm_int(b, 65535)),
                            nir_ishl_imm(b, nir_umin(b, c[1], nir_imm_int(b, 65535)), 16));
      nir_store_ssbo(b, rg, idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   }
   case F_R32F:
   case F_R32UI:   /* the value's bits as they are (write(uint4) to an integer texture) */
      nir_store_ssbo(b, c[0], idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_INT: {   /* values outside the format's range take its nearest value */
      nir_def *wd[4] = { NULL, NULL, NULL, NULL };
      for (unsigned i = 0; i < f->nc; i++) {
         nir_def *q = c[i];
         if (f->bits < 32) {
            const int hi = f->sgn ? (1 << (f->bits - 1)) - 1 : (1 << f->bits) - 1;
            q = f->sgn ? nir_iand_imm(b, nir_imin(b, nir_imax(b, q, nir_imm_int(b, -hi - 1)), nir_imm_int(b, hi)),
                                      (1u << f->bits) - 1)
                       : nir_umin(b, q, nir_imm_int(b, hi));
            q = nir_ishl_imm(b, q, i * f->bits % 32);
         }
         nir_def **d = &wd[i * f->bits / 32];
         *d = *d ? nir_ior(b, *d, q) : q;
      }
      const unsigned n = f->bpp <= 4 ? 1 : f->bpp / 4;
      nir_def *v = nir_vec(b, wd, n);
      nir_store_ssbo(b, f->bpp == 1 ? nir_u2u8(b, v) : f->bpp == 2 ? nir_u2u16(b, v) : v, idx, addr,
                     .align_mul = f->bpp, .write_mask = (1u << n) - 1);
      break;
   }
   case F_R8:
   case F_A8:
      nir_store_ssbo(b, nir_u2u8(b, nir_pack_unorm_4x8(b, nir_vec4(b, f->id == F_A8 ? c[3] : c[0], c[1], c[2], c[3]))),
                     idx, addr, .align_mul = 1, .write_mask = 1);
      break;
   case F_RG8:
      nir_store_ssbo(b, nir_u2u16(b, nir_pack_unorm_4x8(b, val)), idx, addr, .align_mul = 2, .write_mask = 1);
      break;
   case F_RGBA16UN:
      nir_store_ssbo(b, nir_vec2(b, nir_pack_unorm_2x16(b, nir_vec2(b, c[0], c[1])),
                                 nir_pack_unorm_2x16(b, nir_vec2(b, c[2], c[3]))),
                     idx, addr, .align_mul = 8, .write_mask = 3);
      break;
   case F_RG16UN:
      nir_store_ssbo(b, nir_pack_unorm_2x16(b, nir_vec2(b, c[0], c[1])), idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_R16UN:
      nir_store_ssbo(b, nir_u2u16(b, nir_pack_unorm_2x16(b, nir_vec2(b, c[0], c[0]))), idx, addr, .align_mul = 2,
                     .write_mask = 1);
      break;
   case F_RGB10A2: {
      if (f->mtl == 94)
         val = nir_vec4(b, c[2], c[1], c[0], c[3]);
      nir_def *s = nir_fsat(b, val);
      nir_def *q[4];
      for (unsigned i = 0; i < 4; i++)
         q[i] = nir_f2u32(b, nir_fround_even(b, nir_fmul_imm(b, nir_channel(b, s, i), i < 3 ? 1023.0 : 3.0)));
      nir_def *wv = nir_ior(b, nir_ior(b, q[0], nir_ishl_imm(b, q[1], 10)),
                            nir_ior(b, nir_ishl_imm(b, q[2], 20), nir_ishl_imm(b, q[3], 30)));
      nir_store_ssbo(b, wv, idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   }
   case F_SNORM: {
      nir_def *wd[2] = { NULL, NULL };
      const int max = (1 << (f->bits - 1)) - 1;
      for (unsigned i = 0; i < f->nc; i++) {
         nir_def *q = nir_fmin(b, nir_fmax(b, c[i], nir_imm_float(b, -1.0f)), nir_imm_float(b, 1.0f));
         q = nir_iand_imm(b, nir_f2i32(b, nir_fround_even(b, nir_fmul_imm(b, q, max))), (1u << f->bits) - 1);
         q = nir_ishl_imm(b, q, i * f->bits % 32);
         nir_def **d = &wd[i * f->bits / 32];
         *d = *d ? nir_ior(b, *d, q) : q;
      }
      nir_def *v = nir_vec(b, wd, f->bpp == 8 ? 2 : 1);
      nir_store_ssbo(b, f->bpp == 1 ? nir_u2u8(b, v) : f->bpp == 2 ? nir_u2u16(b, v) : v, idx, addr,
                     .align_mul = f->bpp, .write_mask = f->bpp == 8 ? 3 : 1);
      break;
   }
   case F_PACKED16: {
      nir_def *v = nir_imm_int(b, 0);
      for (unsigned i = 0; i < 4; i++) {
         const uint8_t *at = f->packed[i];
         nir_def *q = nir_f2u32(b, nir_fround_even(b, nir_fmul_imm(b, nir_fsat(b, c[i]), (1 << at[1]) - 1)));
         v = nir_ior(b, v, nir_ishl_imm(b, q, at[0]));
      }
      nir_store_ssbo(b, nir_u2u16(b, v), idx, addr, .align_mul = 2, .write_mask = 1);
      break;
   }
   case F_RGB9E5:
      nir_store_ssbo(b, nir_format_pack_r9g9b9e5(b, val), idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_D32F:
      nir_store_ssbo(b, c[0], idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   case F_D16:
      nir_store_ssbo(b, nir_u2u16(b, nir_pack_unorm_2x16(b, nir_vec2(b, c[0], c[0]))), idx, addr, .align_mul = 2,
                     .write_mask = 1);
      break;
   case F_RG11B10F:
      nir_store_ssbo(b, nir_format_pack_11f11f10f(b, val), idx, addr, .align_mul = 4, .write_mask = 1);
      break;
   default:
      break;
   }
}

static void
store_texel(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned t,
            nir_def *x, nir_def *y, nir_def *lod, nir_def *val, nir_def *layer, bool is_3d)
{
   nir_def *pr = mip_param(b, lc, t, lod);
   nir_def *in = nir_iand(b, nir_ult(b, x, nir_channel(b, pr, 0)), nir_ult(b, y, nir_channel(b, pr, 1)));
   if (layer)
      in = nir_iand(b, in, nir_ult(b, layer, tex_layers(b, lc, t, is_3d, lod)));
   nir_push_if(b, in);
   nir_def *addr = nir_iadd(b, nir_imul(b, y, nir_channel(b, pr, 2)), nir_imul_imm(b, x, f->bpp));
   nir_def *base_off = layer_off(b, f, nir_channel(b, pr, 3), layer, nir_channel(b, pr, 1), nir_channel(b, pr, 2));
   if (!def_is_const_zero(base_off))
      addr = nir_iadd(b, base_off, addr);
   nir_def *idx = nir_imm_int(b, MFCS_TEX_SSBO_BASE + (int)t);
   store_texel_at(b, f, idx, addr, val);
   nir_pop_if(b, NULL);
}

static nir_def *
tex_levels(nir_builder *b, const struct lower_ctx *lc, unsigned slot)
{
   if (!lc->ubo)
      return nir_iadd_imm(b, nir_channel(b, param(b, PARAM_TEX + 16 * (lc->tex_param_base + slot), 4), 3), 1);
   return lc->mip_used && slot < MFCS_MAX_TEXTURES
             ? nir_iadd_imm(b, param(b, rp_mip_slot(lc, slot) + 15 * 16, 1), 1) : nir_imm_int(b, 1);
}

/* The same on a memory-path result (vec4 float of the format's red..alpha). */
static nir_def *
swz_apply(nir_builder *b, nir_def *res, uint32_t app, bool integer)
{
   if (!app || res->bit_size != 32)
      return res;
   nir_def *c[4];
   const unsigned n = res->num_components < 4 ? res->num_components : 4;
   for (unsigned i = 0; i < n; i++) {
      const unsigned s = (app >> (8 * i)) & 0xffu;
      c[i] = s == 0 ? nir_imm_int(b, 0) : s == 1 ? (integer ? nir_imm_int(b, 1) : nir_imm_float(b, 1.0f))
           : s - 2 < res->num_components ? nir_channel(b, res, s - 2)
           : nir_imm_float(b, s == 5 ? 1.0f : 0.0f);
   }
   return nir_vec(b, c, n);
}

/* The opposite, for a value a kernel writes: channel c goes to the format channel the swizzle names.
 * A format channel that no swizzle channel names takes its own channel of the value. */
static nir_def *
swz_store(nir_builder *b, nir_def *val, uint32_t app)
{
   if (!app)
      return val;
   nir_def *c[4] = { NULL };
   for (unsigned i = 0; i < 4 && i < val->num_components; i++) {
      const unsigned s = (app >> (8 * i)) & 0xffu;
      if (s >= 2 && !c[s - 2])
         c[s - 2] = nir_channel(b, val, i);
   }
   for (unsigned i = 0; i < 4; i++)
      if (!c[i])
         c[i] = nir_channel(b, val, i);
   return nir_vec(b, c, 4);
}
