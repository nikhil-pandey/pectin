/* Texel fetch, store and query branches of lower_instr from mfcs.c at 6396074.
 * Omit the unrelated TMU, sampling and workgroup operations. */
static bool
reference_lower_instr(nir_builder *b, nir_instr *instr, void *data)
{
   struct lower_ctx *lc = data;
   if (instr->type == nir_instr_type_tex) {
      nir_tex_instr *t = nir_instr_as_tex(instr);
      const unsigned slot = t->texture_index;
      const struct fmt_desc *f = slot_fmt(lc, slot);
      b->cursor = nir_before_instr(instr);
      nir_def *res = NULL;
      const bool is_1d = t->sampler_dim == GLSL_SAMPLER_DIM_1D;
      const bool is_3d = t->sampler_dim == GLSL_SAMPLER_DIM_3D, is_cube = t->sampler_dim == GLSL_SAMPLER_DIM_CUBE;
      if (t->op == nir_texop_txs) {
         const int li = nir_tex_instr_src_index(t, nir_tex_src_lod);
         nir_def *lod = li >= 0 ? t->src[li].src.ssa : NULL;
         nir_def *size = mip_param(b, lc, slot, lod);
         /* width, height (not 1D), then the depth of a 3D texture at that level or the array
          * length (cubes: 6 images per cube) */
         nir_def *c[3];
         unsigned n = 0;
         c[n++] = nir_channel(b, size, 0);
         if (!is_1d)
            c[n++] = nir_channel(b, size, 1);
         if (is_3d || t->is_array) {
            nir_def *ly = tex_layers(b, lc, slot, is_3d, lod);
            c[n++] = is_cube ? nir_udiv_imm(b, ly, 6) : ly;
         }
         while (n < t->def.num_components && n < 3)
            c[n++] = nir_imm_int(b, 0);
         res = t->def.num_components == 1 ? c[0] : nir_vec(b, c, t->def.num_components < 3 ? t->def.num_components : 3);
      } else if (t->op == nir_texop_query_levels) {
         res = tex_levels(b, lc, slot);
      } else {
         int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
         nir_def *coord = t->src[ci].src.ssa;
         if (t->op == nir_texop_txf_ms) {
            /* sample s of pixel (x, y): texel (2x + (s & 1), 2y + (s >> 1)) of the 2x-wide, 2x-tall
             * rows (V3D's sample layout, v3d_nir_lower_txf_ms.c); outside the texture or a sample
             * above 3: zero, as Metal's out-of-bounds reads */
            nir_def *mp = mip_param(b, lc, slot, NULL);
            nir_def *w = nir_channel(b, mp, 0), *h = nir_channel(b, mp, 1);
            nir_def *pitch = nir_channel(b, mp, 2), *base_off = nir_channel(b, mp, 3);
            const int si = nir_tex_instr_src_index(t, nir_tex_src_ms_index);
            nir_def *smp = si >= 0 ? t->src[si].src.ssa : nir_imm_int(b, 0);
            nir_def *x = nir_channel(b, coord, 0), *y = nir_channel(b, coord, 1);
            nir_def *in = nir_iand(b, nir_iand(b, nir_ult(b, x, w), nir_ult(b, y, h)), nir_ult_imm(b, smp, 4));
            x = nir_umin(b, x, nir_iadd_imm(b, w, -1));
            y = nir_umin(b, y, nir_iadd_imm(b, h, -1));
            smp = nir_iand_imm(b, smp, 3);
            nir_def *sx = nir_iadd(b, nir_ishl_imm(b, x, 1), nir_iand_imm(b, smp, 1));
            nir_def *sy = nir_iadd(b, nir_ishl_imm(b, y, 1), nir_ushr_imm(b, smp, 1));
            res = nir_bcsel(b, in, fetch_at(b, lc, f, slot, sx, sy, nir_ishl_imm(b, w, 1), pitch, base_off),
                            nir_imm_vec4(b, 0, 0, 0, 0));
         } else if (t->op == nir_texop_txf) {
            const int li = nir_tex_instr_src_index(t, nir_tex_src_lod);
            nir_def *lod = li >= 0 ? t->src[li].src.ssa : NULL;
            nir_def *mp = mip_param(b, lc, slot, lod);
            nir_def *w = nir_channel(b, mp, 0), *h = nir_channel(b, mp, 1);
            nir_def *pitch = nir_channel(b, mp, 2), *base_off = nir_channel(b, mp, 3);
            /* read(): 1D x | 1D array x, index | 2D x, y | 2D array (and a cube face) x, y, index | 3D x, y, z */
            nir_def *x = nir_channel(b, coord, 0);
            nir_def *y = is_1d ? nir_imm_int(b, 0) : nir_channel(b, coord, 1);
            nir_def *layer = (is_3d || t->is_array) ? nir_channel(b, coord, is_1d ? 1 : 2) : NULL;
            nir_def *in = nir_iand(b, nir_ult(b, x, w), is_1d ? nir_imm_true(b) : nir_ult(b, y, h));
            if (layer)
               in = nir_iand(b, in, nir_ult(b, layer, tex_layers(b, lc, slot, is_3d, lod)));
            x = nir_imin(b, nir_imax(b, x, nir_imm_int(b, 0)), nir_iadd_imm(b, w, -1));
            y = is_1d ? y : nir_imin(b, nir_imax(b, y, nir_imm_int(b, 0)), nir_iadd_imm(b, h, -1));
            if (layer)
               base_off = layer_off(b, f, base_off, nir_umin(b, layer, nir_iadd_imm(b, tex_layers(b, lc, slot, is_3d, lod), -1)),
                                    h, pitch);
            res = nir_bcsel(b, in, fetch_at(b, lc, f, slot, x, y, w, pitch, base_off), nir_imm_vec4(b, 0, 0, 0, 0));
         } else {
            abort();
         }
         if (lc->tex_swz && slot < MFCS_MAX_TEXTURES)
            res = swz_apply(b, res, lc->tex_swz[slot], fmt_is_int(f));
         if (res->num_components != t->def.num_components)
            res = res->num_components > t->def.num_components ? nir_trim_vector(b, res, t->def.num_components)
                                                               : nir_pad_vector(b, res, t->def.num_components);
      }
      if (res->bit_size != t->def.bit_size)
         res = nir_u2uN(b, res, t->def.bit_size);
      nir_def_rewrite_uses(&t->def, res);
      nir_instr_remove(instr);
      return true;
   }
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic != nir_intrinsic_image_store)
      return false;
   const unsigned slot = nir_src_as_uint(in->src[0]);
   const struct fmt_desc *f = slot_fmt(lc, slot);
   if (!f) {
      snprintf(lc->err, lc->err_size, "texture %u (write): no texture bound or unsupported pixel format", slot);
      lc->failed = true;
      return false;
   }
   b->cursor = nir_before_instr(instr);
   nir_def *coord = in->src[1].ssa, *val = in->src[3].ssa, *lod = in->src[4].ssa;
   const nir_alu_type st = nir_intrinsic_src_type(in);
   const bool int_val = nir_alu_type_get_base_type(st) == nir_type_uint || nir_alu_type_get_base_type(st) == nir_type_int;
   const bool int_fmt = fmt_is_int(f);
   if (int_fmt != int_val) {
      /* Metal pairs integer textures with integer writes; anything else has no defined result */
      snprintf(lc->err, lc->err_size, "texture %u (write): %s value for a %s texture", slot,
               int_val ? "integer" : "float", int_fmt ? "integer" : "float");
      lc->failed = true;
      return false;
   }
   if (val->bit_size != 32)
      val = int_val ? nir_u2u32(b, val) : nir_f2f32(b, val);
   const enum glsl_sampler_dim idim = nir_intrinsic_image_dim(in);
   const bool iarr = nir_intrinsic_image_array(in), i1d = idim == GLSL_SAMPLER_DIM_1D;
   const bool i3d = idim == GLSL_SAMPLER_DIM_3D, icube = idim == GLSL_SAMPLER_DIM_CUBE;
   /* write(): 1D x | 1D array x, index | 2D x, y | 2D array / cube x, y, index (face) | cube array
    * x, y, 6 * index + face (air2nir) | 3D x, y, z */
   nir_def *wy = i1d ? nir_imm_int(b, 0) : nir_channel(b, coord, 1);
   nir_def *wl = (i3d || iarr || icube) ? nir_channel(b, coord, i1d ? 1 : 2) : NULL;
   if (lc->tex_swz && slot < MFCS_MAX_TEXTURES)
      val = swz_store(b, val, lc->tex_swz[slot]);
   store_texel(b, lc, f, slot, nir_channel(b, coord, 0), wy, lod, val, wl, i3d);
   nir_instr_remove(instr);
   return true;
}
