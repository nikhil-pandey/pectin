/* Original imageblock flush lowering from graphics/compiler/mfcs.c. */
static bool
decode_ib_flush_fmt(enum pipe_format fmt, unsigned *count, unsigned *bits, bool *is_float)
{
   switch (fmt) {
   case PIPE_FORMAT_R16_UINT:          *count = 1; *bits = 16; *is_float = false; return true;
   case PIPE_FORMAT_R16G16_UINT:       *count = 2; *bits = 16; *is_float = false; return true;
   case PIPE_FORMAT_R16G16B16_UINT:    *count = 3; *bits = 16; *is_float = false; return true;
   case PIPE_FORMAT_R16G16B16A16_UINT: *count = 4; *bits = 16; *is_float = false; return true;
   case PIPE_FORMAT_R32_UINT:          *count = 1; *bits = 32; *is_float = false; return true;
   case PIPE_FORMAT_R32G32_UINT:       *count = 2; *bits = 32; *is_float = false; return true;
   case PIPE_FORMAT_R32G32B32_UINT:    *count = 3; *bits = 32; *is_float = false; return true;
   case PIPE_FORMAT_R32G32B32A32_UINT: *count = 4; *bits = 32; *is_float = false; return true;
   case PIPE_FORMAT_R16_FLOAT:          *count = 1; *bits = 16; *is_float = true; return true;
   case PIPE_FORMAT_R16G16_FLOAT:       *count = 2; *bits = 16; *is_float = true; return true;
   case PIPE_FORMAT_R16G16B16_FLOAT:    *count = 3; *bits = 16; *is_float = true; return true;
   case PIPE_FORMAT_R16G16B16A16_FLOAT: *count = 4; *bits = 16; *is_float = true; return true;
   case PIPE_FORMAT_R32_FLOAT:          *count = 1; *bits = 32; *is_float = true; return true;
   case PIPE_FORMAT_R32G32_FLOAT:       *count = 2; *bits = 32; *is_float = true; return true;
   case PIPE_FORMAT_R32G32B32_FLOAT:    *count = 3; *bits = 32; *is_float = true; return true;
   case PIPE_FORMAT_R32G32B32A32_FLOAT: *count = 4; *bits = 32; *is_float = true; return true;
   default: return false;
   }
}

static void
emit_ib_pixel_copy(nir_builder *b, const struct lower_ctx *lc, const struct fmt_desc *f, unsigned slot,
                   unsigned count, unsigned bits, bool is_float,
                   uint32_t ib_w, uint32_t ib_shared_base, uint32_t ib_pixel_bytes,
                   nir_def *tex_w, nir_def *tex_h, nir_def *tex_pitch, nir_def *tex_base, bool have_base,
                   nir_def *ox, nir_def *oy, bool ox_zero, bool oy_zero,
                   nir_def *dx, nir_def *dy, nir_def *member_off, bool member_zero,
                   nir_def *x, nir_def *y, nir_def *linear_i, bool linear_ib_match)
{
   nir_def *tx = nir_iadd(b, dx, x);
   nir_def *ty = nir_iadd(b, dy, y);
   nir_def *in = nir_iand(b, nir_ult(b, tx, tex_w), nir_ult(b, ty, tex_h));
   nir_push_if(b, in);
   {
      nir_def *ib_idx;
      if (linear_ib_match && linear_i) {
         ib_idx = linear_i;
      } else {
         nir_def *ix = ox_zero ? x : nir_iadd(b, ox, x);
         nir_def *iy = oy_zero ? y : nir_iadd(b, oy, y);
         ib_idx = nir_iadd(b, nir_imul_imm(b, iy, (int)ib_w), ix);
      }
      nir_def *off = nir_iadd_imm(b, nir_imul_imm(b, ib_idx, (int)ib_pixel_bytes), (int)ib_shared_base);
      if (!member_zero)
         off = nir_iadd(b, off, member_off);

      nir_def *addr = nir_iadd(b, nir_imul(b, ty, tex_pitch), nir_imul_imm(b, tx, f->bpp));
      if (have_base)
         addr = nir_iadd(b, tex_base, addr);
      nir_def *ssbo_idx = nir_imm_int(b, MFCS_TEX_SSBO_BASE + (int)slot);

      /* Raw bit-exact copy fast paths (zero f16<->f32 conversion round-trip). */
      if (count == 4 && bits == 16 && is_float && f->id == F_RGBA16F) {
         nir_def *raw = nir_load_shared(b, 2, 32, off, .align_mul = 8, .align_offset = 0);
         nir_store_ssbo(b, raw, ssbo_idx, addr, .align_mul = 8, .write_mask = 3);
      } else if (count == 4 && bits == 32 && is_float && f->id == F_RGBA32F) {
         nir_def *raw = nir_load_shared(b, 4, 32, off, .align_mul = 8, .align_offset = 0);
         nir_store_ssbo(b, raw, ssbo_idx, addr, .align_mul = 16, .write_mask = 0xf);
      } else if (count == 2 && bits == 16 && is_float && f->id == F_RG16F) {
         nir_def *raw = nir_load_shared(b, 1, 32, off, .align_mul = 4, .align_offset = 0);
         nir_store_ssbo(b, raw, ssbo_idx, addr, .align_mul = 4, .write_mask = 1);
      } else {
         const unsigned align = (count * (bits / 8)) >= 8 ? 8 : 4;
         nir_def *v = nir_load_shared(b, count, bits, off, .align_mul = align, .align_offset = 0);
         if (bits == 16)
            v = is_float ? nir_f2f32(b, v) : nir_u2u32(b, v);
         pectin_texel_write_at(sample_builder(b, lc, f, slot), ssbo_idx, addr, nir_pad_vec4(b, v));
      }
   }
   nir_pop_if(b, NULL);
}

static bool
reference_lower_imageblock_flushes(nir_shader *s, struct lower_ctx *lc, uint32_t phys_wg_size,
                         uint32_t ib_shared_base, uint32_t ib_pixel_bytes)
{
   NIR_PASS(_, s, nir_opt_constant_folding);
   NIR_PASS(_, s, nir_opt_algebraic);

   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   nir_intrinsic_instr **flushes = NULL;
   uint32_t nfl = 0, cap = 0;
   nir_foreach_block(blk, impl) {
      nir_foreach_instr(instr, blk) {
         if (is_ib_flush(instr)) {
            if (nfl == cap) {
               cap = cap ? cap * 2 : 8;
               flushes = realloc(flushes, cap * sizeof(*flushes));
            }
            flushes[nfl++] = nir_instr_as_intrinsic(instr);
         }
      }
   }
   if (!nfl) {
      free(flushes);
      return true;
   }

   const uint32_t ib_w = lc->ib_w ? lc->ib_w : 1u;
   for (uint32_t fi = 0; fi < nfl; fi++) {
      nir_intrinsic_instr *in = flushes[fi];
      const unsigned slot = nir_src_as_uint(in->src[0]);
      const struct fmt_desc *f = slot_fmt(lc, slot);
      if (!f) {
         snprintf(lc->err, lc->err_size, "texture %u (write): no texture bound or unsupported pixel format", slot);
         lc->failed = true;
         free(flushes);
         return false;
      }
      unsigned count = 4, bits = 16;
      bool is_float = true;
      if (!decode_ib_flush_fmt(nir_intrinsic_format(in), &count, &bits, &is_float)) {
         snprintf(lc->err, lc->err_size, "imageblock flush: unsupported slice format");
         lc->failed = true;
         free(flushes);
         return false;
      }

      const bool parallel = is_parallel_ib_flush(&in->instr) && phys_wg_size > 1u;
      nir_builder b = nir_builder_at(nir_before_instr(&in->instr));

      nir_def *dst_sz = in->src[1].ssa;
      nir_def *member_off = in->src[2].ssa;
      nir_def *orig = in->src[3].ssa;
      nir_def *lod = in->src[4].ssa;

      nir_def *dx = nir_channel(&b, dst_sz, 0), *dy = nir_channel(&b, dst_sz, 1);
      nir_def *sx = nir_channel(&b, dst_sz, 2), *sy = nir_channel(&b, dst_sz, 3);
      nir_def *ox = nir_channel(&b, orig, 0), *oy = nir_channel(&b, orig, 1);

      uint32_t sx_c = 0, sy_c = 0, ox_c = 0, oy_c = 0, mo_c = 0;
      const bool sx_const = extract_const_u32(dst_sz, 2, &sx_c, 0);
      const bool sy_const = extract_const_u32(dst_sz, 3, &sy_c, 0);
      const bool ox_zero = extract_const_u32(orig, 0, &ox_c, 0) && ox_c == 0;
      const bool oy_zero = extract_const_u32(orig, 1, &oy_c, 0) && oy_c == 0;
      const bool mo_zero = extract_const_u32(member_off, 0, &mo_c, 0) && mo_c == 0;
      const bool sx_pow2 = sx_const && sx_c > 0 && (sx_c & (sx_c - 1u)) == 0;
      const unsigned sx_shift = sx_pow2 ? (unsigned)__builtin_ctz(sx_c) : 0u;
      const bool linear_ib_match = ox_zero && oy_zero && sx_const && sx_c == ib_w;

      /* Hoist loop-invariant texture mip parameters once before the flush loop. */
      nir_def *pr = pectin_texel_mip(sample_builder(&b, lc, f, slot), lod);
      nir_def *tex_w = nir_channel(&b, pr, 0);
      nir_def *tex_h = nir_channel(&b, pr, 1);
      nir_def *tex_pitch = nir_channel(&b, pr, 2);
      nir_def *tex_base = nir_channel(&b, pr, 3);
      const bool have_base = !def_is_const_zero(tex_base);

      if (parallel && sx_const && sy_const && (uint64_t)sx_c * sy_c <= phys_wg_size) {
         /* Fast path: every physical thread copies at most 1 pixel (zero loop overhead). */
         const uint32_t total_c = sx_c * sy_c;
         if (total_c > 0) {
            nir_def *tid = nir_load_local_invocation_index(&b);
            nir_if *guard = NULL;
            if (total_c < phys_wg_size)
               guard = nir_push_if(&b, nir_ult_imm(&b, tid, total_c));
            nir_def *x, *y;
            if (sx_pow2) {
               x = nir_iand_imm(&b, tid, (int)(sx_c - 1u));
               y = nir_ushr_imm(&b, tid, (int)sx_shift);
            } else {
               y = nir_udiv_imm(&b, tid, sx_c);
               x = nir_isub(&b, tid, nir_imul_imm(&b, y, (int)sx_c));
            }
            emit_ib_pixel_copy(&b, lc, f, slot, count, bits, is_float, ib_w, ib_shared_base, ib_pixel_bytes,
                               tex_w, tex_h, tex_pitch, tex_base, have_base,
                               ox, oy, ox_zero, oy_zero, dx, dy, member_off, mo_zero,
                               x, y, tid, linear_ib_match);
            if (guard)
               nir_pop_if(&b, guard);
         }
      } else {
         /* Flat parallel loop (stride = phys_wg_size) or serial fallback (stride = 1). */
         nir_def *total = (sx_const && sy_const) ? nir_imm_int(&b, (int)(sx_c * sy_c)) : nir_imul(&b, sx, sy);
         nir_def *start = parallel ? nir_load_local_invocation_index(&b) : nir_imm_int(&b, 0);
         const uint32_t step = parallel ? phys_wg_size : 1u;

         nir_variable *ri = nir_local_variable_create(impl, glsl_uint_type(), "ib_i");
         nir_store_var(&b, ri, start, 1);
         nir_push_loop(&b);
         {
            nir_def *i = nir_load_var(&b, ri);
            nir_push_if(&b, nir_uge(&b, i, total));
            nir_jump(&b, nir_jump_break);
            nir_pop_if(&b, NULL);
            nir_def *x, *y;
            if (sx_pow2) {
               x = nir_iand_imm(&b, i, (int)(sx_c - 1u));
               y = nir_ushr_imm(&b, i, (int)sx_shift);
            } else if (sx_const && sx_c > 0) {
               y = nir_udiv_imm(&b, i, sx_c);
               x = nir_isub(&b, i, nir_imul_imm(&b, y, (int)sx_c));
            } else {
               y = nir_udiv(&b, i, sx);
               x = nir_isub(&b, i, nir_imul(&b, y, sx));
            }
            emit_ib_pixel_copy(&b, lc, f, slot, count, bits, is_float, ib_w, ib_shared_base, ib_pixel_bytes,
                               tex_w, tex_h, tex_pitch, tex_base, have_base,
                               ox, oy, ox_zero, oy_zero, dx, dy, member_off, mo_zero,
                               x, y, i, linear_ib_match);
            nir_store_var(&b, ri, nir_iadd_imm(&b, i, (int)step), 1);
         }
         nir_pop_loop(&b, NULL);
      }

      nir_instr_remove(&in->instr);
   }

   free(flushes);
   nir_progress(true, impl, nir_metadata_none);
   NIR_PASS(_, s, nir_lower_vars_to_ssa);
   NIR_PASS(_, s, nir_opt_dce);
   NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL);
   return true;
}
