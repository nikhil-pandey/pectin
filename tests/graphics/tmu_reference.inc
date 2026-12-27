/* Compute texture access from texture_access.h before the Rust port. */
// A single-level image needs a full tiled copy before filtered hardware
// sampling. For a small number of invocations that copy can cost more than
// the entire dispatch. Base the decision on the unpadded source footprint.
// This is a cost estimate, not a bound on the shader's memory accesses.
static inline bool
reference_prefer_raster_reads(const struct mfcs_texture *src, const uint32_t groups[3],
                    const uint32_t local[3], const uint32_t *threads)
{
   if (src->kind != MFCS_TEX_2D || src->layers > 1 || src->levels > 1)
      return false;
   const uint64_t pixels = (uint64_t)src->width * src->height;
   if (pixels < (1u << 20))
      return false;

   const uint64_t x = threads ? threads[0] : (uint64_t)groups[0] * local[0];
   const uint64_t y = threads ? threads[1] : (uint64_t)groups[1] * local[1];
   const uint64_t z = threads ? threads[2] : (uint64_t)groups[2] * local[2];
   // Leave headroom for four-tap filtering and repeated reads. Use
   // division so the product of very large group counts cannot wrap.
   return z == 1 && x && y && x <= pixels / 16 / y;
}

// A texture slot can appear in more than one instruction, including
// sampled and unfiltered uses. Once a fetch is unknown it remains so for
// the entire compiled variant, irrespective of lowering order.
static inline void
reference_record_fetch(struct compute_fetches *uses, unsigned slot, bool constant_zero)
{
   if (constant_zero) uses->base |= 1u << slot;
   else uses->other |= 1u << slot;
}

// Keep backing memory shared with another active binding on its existing
// path. In particular a sampler may need a full copy of the same view.
static inline bool
reference_base_copy_only(struct compute_fetches uses, unsigned slot, const struct mfcs_bindings *bind,
               uint32_t active_textures, uint32_t written_buffers)
{
   const struct mfcs_texture *src = &bind->textures[slot];
   const uint32_t bit = 1u << slot;
   if (!(uses.base & ~uses.other & bit) || src->kind != MFCS_TEX_2D || src->layers > 1 ||
       src->levels <= 1 || src->levels > MFCS_MAX_LEVELS || !src->handle)
      return false;
   for (unsigned i = 0; i < MFCS_MAX_TEXTURES; ++i)
      if (i != slot && (active_textures & (1u << i)) && bind->textures[i].handle == src->handle)
         return false;
   for (unsigned i = 0; i < MFCS_MAX_BUFFERS; ++i)
      if ((written_buffers & (1u << i)) && bind->buffers[i].handle == src->handle)
         return false;
   return true;
}

/* TMU and texture dispatcher from mfcs.c before the Rust port. Only
 * texture instructions participate in this comparison. */
static float smp_lod_min_f(const struct sampler_key *k) { return k->lod_min / (float)SMP_LOD_ONE; }
static float smp_lod_max_f(const struct sampler_key *k) { return (SMP_LOD_TOP - k->lod_max_c) / (float)SMP_LOD_ONE; }

static const struct sampler_key *
smp_key(struct lower_ctx *lc, unsigned s)
{
   unsigned k = s < MFCS_MAX_SAMPLERS ? s
              : (s >= MF_AIR_INLINE_SAMPLER_BASE && s < MF_AIR_INLINE_SAMPLER_BASE + MF_AIR_MAX_INLINE_SAMPLERS)
                 ? MFCS_MAX_SAMPLERS + (s - MF_AIR_INLINE_SAMPLER_BASE) : ~0u;
   if (k == ~0u || !lc->smp[k].used)
      return NULL;
   return &lc->smp[k];
}

/* V3D truncates linear filter weights to eight fractional bits. Bias by half a step
 * at the sampled level to round to nearest. Nearest sampling must keep exact texel edges. */
/* Clamp before rounding explicit LODs down to a multiple of 1/64. */
static void
tmu_quantise_lod(nir_builder *b, nir_tex_instr *t, const struct sampler_key *s)
{
   const int li = t->op == nir_texop_txl ? nir_tex_instr_src_index(t, nir_tex_src_lod) : -1;
   if (li < 0 || s->mip != 2)
      return;
   b->cursor = nir_before_instr(&t->instr);
   nir_def *lod = t->src[li].src.ssa;
   lod = nir_fmax(b, lod, nir_imm_float(b, smp_lod_min_f(s)));
   lod = nir_fmin(b, lod, nir_imm_float(b, smp_lod_max_f(s)));
   lod = nir_fmul_imm(b, nir_ffloor(b, nir_fmul_imm(b, lod, 64.0)), 1.0 / 64.0);
   nir_src_rewrite(&t->src[li].src, lod);
}

static void
tmu_round_subtexel(nir_builder *b, nir_tex_instr *t, const struct sampler_key *s, struct lower_ctx *lc)
{
   const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
   if (ci < 0)
      return;
   nir_def *coord = t->src[ci].src.ssa;
   if (coord->num_components < 2 || coord->bit_size != 32)
      return;
   if (coord->num_components > 4) {
      snprintf(lc->err, lc->err_size, "unsupported texture vector shape");
      lc->failed = true;
      return;
   }
   nir_def *bias;
   if (t->sampler_dim == GLSL_SAMPLER_DIM_RECT) {
      bias = nir_imm_float(b, 1.0f / 512.0f);
   } else {
      nir_def *size = nir_get_texture_size(b, t);   /* ivec2, the base level */
      b->cursor = nir_before_instr(&t->instr);
      const int li = t->op == nir_texop_txl ? nir_tex_instr_src_index(t, nir_tex_src_lod) : -1;
      if (li < 0 && s->mip) {
         /* When the sampler clamps force one mip level, round in texels of that level. */
         const float lmin = fmaxf(smp_lod_min_f(s), 0.0f), lmax = fmaxf(smp_lod_max_f(s), 0.0f);
         int lv0, lv1;
         if (s->mip == 1) {
            lv0 = (int)fmaxf(ceilf(fminf(lmin, lmax) - 0.5f), 0.0f);
            lv1 = (int)fmaxf(ceilf(lmax - 0.5f), 0.0f);
         } else {
            /* one level only for an LOD pinned to a whole number: any fraction blends in the next */
            lv0 = (int)floorf(fminf(lmin, lmax));
            lv1 = fminf(lmin, lmax) == lmax && lmax == floorf(lmax) ? lv0 : -1;
         }
         if (lv0 == lv1 && lv0 > 0)
            size = nir_imax(b, nir_ishr_imm(b, size, lv0 < 15 ? lv0 : 15), nir_imm_int(b, 1));
      }
      if (li >= 0 && s->mip) {
         /* Use the clamped level for nearest sampling and the finer level for a linear blend. */
         nir_def *lod = t->src[li].src.ssa;
         lod = nir_fmax(b, lod, nir_imm_float(b, smp_lod_min_f(s)));
         lod = nir_fmin(b, lod, nir_imm_float(b, smp_lod_max_f(s)));
         lod = nir_fmax(b, lod, nir_imm_float(b, 0.0f));
         if (s->mip == 1)
            lod = nir_fadd_imm(b, lod, 0.5);
         nir_def *lv = nir_imin(b, nir_f2i32(b, nir_ffloor(b, lod)), nir_imm_int(b, 15));
         size = nir_imax(b, nir_ishr(b, size, lv), nir_imm_int(b, 1));
      }
      bias = nir_frcp(b, nir_fmul_imm(b, nir_i2f32(b, nir_trim_vector(b, size, 2)), 512.0));
   }
   nir_def *xy = nir_fadd(b, nir_trim_vector(b, coord, 2), bias);
   nir_def *c[4];
   for (unsigned i = 0; i < coord->num_components; i++)
      c[i] = i < 2 ? nir_channel(b, xy, i) : nir_channel(b, coord, i);
   nir_src_rewrite(&t->src[ci].src, nir_vec(b, c, coord->num_components));
}

/* Hand a texture read to the TMU: assign the combined unit, scale pixel
 * coordinates of unnormalised samplers. false = use the memory path. */
static bool
rp_tmu_try(nir_builder *b, struct lower_ctx *lc, nir_tex_instr *t, const struct fmt_desc *f, unsigned slot)
{
   if (lc->tmu_forbidden_mask & (1u << slot))
      return false;
   enum mf_format mf;
   uint8_t sw[4];
   bool is32;
   if (!tmu_format(f, &mf, sw, &is32))
      return false;
   if (t->is_array || t->is_shadow || t->sampler_dim != GLSL_SAMPLER_DIM_2D || t->dest_type != nir_type_float32)
      return false;
   const bool sampled = t->op == nir_texop_tex || t->op == nir_texop_txb || t->op == nir_texop_txl ||
                        t->op == nir_texop_txd;
   if (!sampled && t->op != nir_texop_txf)
      return false;
   if (nir_tex_instr_src_index(t, nir_tex_src_offset) >= 0)
      return false;
   /* min_lod_clamp: the TMU's minimum LOD is sampler state, this one is per sample - the memory
    * path applies it */
   if (nir_tex_instr_src_index(t, nir_tex_src_min_lod) >= 0)
      return false;
   unsigned skey = 0xff;
   const struct sampler_key *s = NULL;
   if (sampled) {
      s = smp_key(lc, t->sampler_index);
      if (!s)
         return false;
      if (is32 && (s->min_linear || s->mag_linear))
         return false;
      skey = (unsigned)(s - lc->smp);
   }
   unsigned u;
   for (u = 0; u < *lc->nunits; u++)
      if (lc->units[u].tex == slot && lc->units[u].smp == skey)
         break;
   const unsigned max_u = lc->max_units ? lc->max_units : MF_MAX_DRAW_TEXTURES;
   if (u == *lc->nunits) {
      if (u >= max_u)
         return false;
      lc->units[u].tex = (uint8_t)slot;
      lc->units[u].smp = (uint8_t)skey;
      (*lc->nunits)++;
   }
   if (lc->fetches)
      reference_record_fetch(lc->fetches, slot, fetches_base_level(t));
   if (is32)
      *lc->tex32 |= 1u << u;
   if (sampled && !s->normalized) {
      /* Pixel coordinates go to the TMU as they are: a RECT lookup, for which Mesa's V3D
       * compiler sets "unnormalized coordinates" in TMU config parameter 1. Dividing them by
       * the size instead (as before) made coordinate / size * size land just below integer
       * coordinates: nearest picked the texel before a texel boundary and linear lost the exact
       * 0.5 weights there, where Apple GPUs (M5 Max, r2/host/mps_integral_oracle) are exact -
       * MPS samples its integral images at integer pixel coordinates. */
      const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
      nir_def *coord = t->src[ci].src.ssa;
      if (coord->num_components > 2)
         nir_src_rewrite(&t->src[ci].src, nir_trim_vector(b, coord, 2));
      t->sampler_dim = GLSL_SAMPLER_DIM_RECT;
      t->coord_components = 2;
   }
   if (b->shader->info.stage == MESA_SHADER_COMPUTE && t->op == nir_texop_tex) {
      nir_tex_instr_add_src(t, nir_tex_src_lod, nir_imm_float(b, 0.0f));
      t->op = nir_texop_txl;
   }
   t->texture_index = u;
   t->sampler_index = u;
   if (t->op == nir_texop_txf)
      t->backend_flags = u;
   if (sampled)
      tmu_quantise_lod(b, t, s);
   if (sampled && s->min_linear && s->mag_linear)
      tmu_round_subtexel(b, t, s, lc);
   return true;
}

static bool
reference_lower_instr(nir_builder *b, nir_instr *instr, void *data)
{
   struct lower_ctx *lc = data;
   if (instr->type == nir_instr_type_tex) {
      nir_tex_instr *t = nir_instr_as_tex(instr);
      const unsigned slot = t->texture_index;
      const struct fmt_desc *f = slot_fmt(lc, slot);
      b->cursor = nir_before_instr(instr);
      if (lc->units && f && rp_tmu_try(b, lc, t, f, slot))
         return true;
      nir_def *res = NULL;
      const bool is_1d = t->sampler_dim == GLSL_SAMPLER_DIM_1D;
      const bool is_3d = t->sampler_dim == GLSL_SAMPLER_DIM_3D;
      const struct pectin_sample_builder builder = sample_builder(b, lc, f, slot);
      const bool sampled = t->op == nir_texop_tex || t->op == nir_texop_txb || t->op == nir_texop_txl ||
                           t->op == nir_texop_txd;
      if (t->op == nir_texop_txs) {
         res = pectin_texel_size(builder, nir_get_tex_src(t, nir_tex_src_lod), sample_dimension(t->sampler_dim),
                                 t->is_array, t->def.num_components);
      } else if (t->op == nir_texop_query_levels) {
         res = pectin_texel_levels(builder);
      } else if (t->op == nir_texop_lod) {
         /* clamped to the sampler's range and the texture's levels, and as computed; kernels have no derivatives */
         const struct sampler_key *s = smp_key(lc, t->sampler_index);
         const int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
         if (!s) {
            snprintf(lc->err, lc->err_size, "sampler %u: no sampler bound", t->sampler_index);
            lc->failed = true;
            return false;
         }
         res = lower_sample(builder, t, s, t->src[ci].src.ssa);
      } else if (!f && lc->unbound_zero && t->texture_index < MFCS_MAX_TEXTURES) {
         res = nir_imm_zero(b, t->def.num_components, t->def.bit_size);
      } else if (!f) {
         snprintf(lc->err, lc->err_size, "texture %u: no texture bound or unsupported pixel format", slot);
         lc->failed = true;
         return false;
      } else if (fmt_is_tmu_only(f)) {
         snprintf(lc->err, lc->err_size, "texture %u: format %u requires a native 2D TMU read or sample", slot, f->mtl);
         lc->failed = true;
         return false;
      } else if (fmt_is_int(f) ? (t->dest_type != nir_type_uint32 && t->dest_type != nir_type_int32) || t->is_shadow
                               : t->dest_type != nir_type_float32) {
         snprintf(lc->err, lc->err_size, "texture %u: unsupported read type or operation for format %u", slot, f->mtl);
         lc->failed = true;
         return false;
      } else if (t->op == nir_texop_tg4 && (is_3d || is_1d)) {
         /* Metal has no gather for 1D or 3D textures (AIR never asks) */
         snprintf(lc->err, lc->err_size, "texture %u: gather from a %s texture is not supported", slot,
                  is_3d ? "3D" : "1D");
         lc->failed = true;
         return false;
      } else if (t->op != nir_texop_txf && t->op != nir_texop_txf_ms && t->op != nir_texop_tg4 && !sampled) {
         snprintf(lc->err, lc->err_size, "texture %u: texture operation %u is not supported", slot, (unsigned)t->op);
         lc->failed = true;
         return false;
      } else {
         int ci = nir_tex_instr_src_index(t, nir_tex_src_coord);
         nir_def *coord = t->src[ci].src.ssa;
         if (t->op == nir_texop_txf_ms) {
            res = pectin_texel_read_ms(builder, coord, nir_get_tex_src(t, nir_tex_src_ms_index));
         } else if (t->op == nir_texop_txf) {
            res = pectin_texel_read(builder, coord, nir_get_tex_src(t, nir_tex_src_lod),
                                    sample_dimension(t->sampler_dim), t->is_array);
         } else {
            const struct sampler_key *s = smp_key(lc, t->sampler_index);
            if (!s) {
               snprintf(lc->err, lc->err_size, "sampler %u: no sampler bound", t->sampler_index);
               lc->failed = true;
               return false;
            }
            res = lower_sample(builder, t, s, coord);
         }
         if (t->is_shadow && t->op != nir_texop_tg4)
            res = nir_channel(b, res, 0);
         else if (builder.swizzle && res->bit_size == 32)
            res = pectin_texel_swizzle(builder, res, res->num_components);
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
   return false;
}

static void
reference_scan_textures(nir_shader *s, uint32_t *tex_mask, uint32_t *smp_mask)
{
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type != nir_instr_type_tex)
               continue;
            nir_tex_instr *t = nir_instr_as_tex(instr);
            *tex_mask |= 1u << (t->texture_index & 31);
            if (t->op != nir_texop_txf && t->op != nir_texop_txf_ms && t->op != nir_texop_txs &&
                t->op != nir_texop_query_levels)
               *smp_mask |= 1u << (t->sampler_index & 31);
         }
      }
   }
}

/* Which fragment texture slots are only ever sampled/read in ways the TMU path
 * takes (rp_tmu_try), and which argument samplers are only used with them. */
static void
reference_scan_tmu(nir_shader *s, unsigned units, uint32_t *tex_ok, uint32_t *smp_ok, uint32_t tex_smp[MFCS_MAX_TEXTURES])
{
   uint32_t tex_bad = 0, smp_bad = 0, tex_seen = 0, smp_seen = 0;
   memset(tex_smp, 0, MFCS_MAX_TEXTURES * sizeof(tex_smp[0]));
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type != nir_instr_type_tex)
               continue;
            nir_tex_instr *t = nir_instr_as_tex(instr);
            const uint32_t tb = 1u << (t->texture_index & 31);
            tex_seen |= tb;
            const bool sampled = t->op == nir_texop_tex || t->op == nir_texop_txb || t->op == nir_texop_txl ||
                                 t->op == nir_texop_txd, lod = t->op == nir_texop_lod;
            if (sampled || lod) {
               smp_seen |= 1u << (t->sampler_index & 31);
               if ((t->texture_index & 31) < MFCS_MAX_TEXTURES)
                  tex_smp[t->texture_index & 31] |= 1u << (t->sampler_index & 31);
            }
            if (t->op == nir_texop_txs)
               continue;   /* size queries read the parameter block */
            const bool ok = (sampled || t->op == nir_texop_txf) && !t->is_array && !t->is_shadow &&
                            t->sampler_dim == GLSL_SAMPLER_DIM_2D && t->dest_type == nir_type_float32 &&
                            nir_tex_instr_src_index(t, nir_tex_src_offset) < 0 &&
                            nir_tex_instr_src_index(t, nir_tex_src_min_lod) < 0;
            if (!ok) {
               tex_bad |= tb;
               if (sampled || lod)
                  smp_bad |= 1u << (t->sampler_index & 31);
            }
         }
      }
   }
   /* a sampler shared with a memory-path slot keeps its full key */
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type != nir_instr_type_tex)
               continue;
            nir_tex_instr *t = nir_instr_as_tex(instr);
            if (tex_bad & (1u << (t->texture_index & 31)))
               smp_bad |= 1u << (t->sampler_index & 31);
         }
      }
   }
   *tex_ok = tex_seen & ~tex_bad;
   *smp_ok = smp_seen & ~smp_bad;
   /* if the units could run out, some reads would fall back to the memory
    * path, which needs the exact format: keep full keys then */
   uint32_t pairs[MF_MAX_DRAW_TEXTURES + 1], npairs = 0;
   nir_foreach_function_impl(impl, s) {
      nir_foreach_block(block, impl) {
         nir_foreach_instr(instr, block) {
            if (instr->type != nir_instr_type_tex || npairs > MF_MAX_DRAW_TEXTURES)
               continue;
            nir_tex_instr *t = nir_instr_as_tex(instr);
            if (!(*tex_ok & (1u << (t->texture_index & 31))) || t->op == nir_texop_txs)
               continue;
            const uint32_t pr = (t->texture_index << 8) | (t->op == nir_texop_txf ? 0xff : t->sampler_index);
            uint32_t i;
            for (i = 0; i < npairs && pairs[i] != pr; i++)
               ;
            if (i == npairs)
               pairs[npairs++] = pr;
         }
      }
   }
   if (npairs > units)
      *tex_ok = *smp_ok = 0;
}
