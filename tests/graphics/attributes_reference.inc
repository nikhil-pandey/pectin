/* Original render attribute lowering from graphics/compiler/mfcs.c at 9ae9698. */
/* V3D has no base-vertex system value: read the draw's baseVertex from the parameter block */
static bool
reference_rp_lower_base_vertex(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   (void)data;
   if (in->intrinsic != nir_intrinsic_load_base_vertex)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def_replace(&in->def, param(b, RP_PARAM_BASE_VERTEX, 1));
   return true;
}

/* [[point_size]] in a point draw, as Apple's GPUs draw it (tests/mfcs/pt_capture.m): sizes
 * from 511 up, +inf and NaN make 511-pixel points; sizes below 1/16 (0 and negative ones) make
 * none. V3D takes the size from the VPM as it is, after the compiler's clamp to at least 1
 * (vir.c: nir_lower_point_size(1, 0)), so the clamp at the top is made here and a point too
 * small to cover anything is moved out of the clip volume: at x = -4w a 1-pixel point lies
 * 1.5 viewport widths left of the viewport, which bounds the clip window (mf_job_draw). Sizes
 * from 1/16 to 1 draw 1-pixel points on V3D; Apple's cover the pixel centres they enclose
 * (none, or one). Negative sizes: Apple draws a malformed square below and right of the
 * vertex; not reproduced. */
static void
reference_rp_lower_point_size(nir_shader *vs)
{
   nir_variable *ps = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_PSIZ);
   nir_variable *pos = nir_find_variable_with_location(vs, nir_var_shader_out, VARYING_SLOT_POS);
   if (!ps || !pos || !glsl_type_is_scalar(ps->type) || glsl_get_vector_elements(pos->type) != 4 ||
       glsl_get_bit_size(pos->type) != 32)
      return;
   nir_function_impl *impl = nir_shader_get_entrypoint(vs);
   nir_builder b = nir_builder_at(nir_after_impl(impl));
   nir_def *sz = nir_load_var(&b, ps);
   const unsigned bits = sz->bit_size;
   if (bits != 32)
      sz = nir_f2f32(&b, sz);
   sz = nir_bcsel(&b, nir_fneu(&b, sz, sz), nir_imm_float(&b, 511.0f), nir_fmin(&b, sz, nir_imm_float(&b, 511.0f)));
   nir_def *none = nir_flt_imm(&b, sz, 1.0f / 16.0f);
   nir_store_var(&b, ps, bits != 32 ? nir_f2fN(&b, sz, bits) : sz, 0x1);
   nir_def *p = nir_load_var(&b, pos);
   nir_store_var(&b, pos, nir_bcsel(&b, none, nir_imm_vec4(&b, -4.0f, -4.0f, 0.5f, 1.0f), p), 0xf);
   nir_progress(true, impl, nir_metadata_control_flow);
}

/* V3D's fragment shaders cannot write stencil. The draw is made in steps: step 0 draws everything else and
 * clears the stencil, step 1 + n draws only where bit n of the returned value is set, and sets that bit. */
static void
reference_rp_lower_stencil(nir_shader *fs, unsigned step)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(fs);
   nir_variable *var = nir_find_variable_with_location(fs, nir_var_shader_out, FRAG_RESULT_STENCIL);
   if (step && var) {
      nir_builder b = nir_builder_at(nir_after_impl(impl));
      nir_demote_if(&b, nir_ieq_imm(&b, nir_iand_imm(&b, nir_load_var(&b, var), 1u << (step - 1)), 0));
      fs->info.fs.uses_discard = true;
   }
   nir_foreach_shader_out_variable_safe(out, fs) {
      if (out != var && !step)
         continue;
      out->data.mode = nir_var_shader_temp;
      if (out->data.location != FRAG_RESULT_SAMPLE_MASK)
         fs->info.outputs_written &= ~BITFIELD64_BIT(out->data.location);
   }
   nir_progress(true, impl, nir_metadata_control_flow);
   nir_fixup_deref_modes(fs);
   NIR_PASS(_, fs, nir_lower_global_vars_to_local);
   NIR_PASS(_, fs, nir_lower_vars_to_ssa);
}

/* [[point_coord]] with its origin at the lower left corner (the render pass's pointCoordYFlipEnabled) */
static bool
reference_rp_flip_point_coord(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   if (in->intrinsic != nir_intrinsic_load_deref)
      return false;
   const nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_in || var->data.location != VARYING_SLOT_PNTC || in->def.num_components != 2)
      return false;
   b->cursor = nir_after_instr(&in->instr);
   nir_def *flipped = nir_vec2(b, nir_channel(b, &in->def, 0), nir_fsub_imm(b, 1.0, nir_channel(b, &in->def, 1)));
   nir_def_rewrite_uses_after(&in->def, flipped);
   return true;
}

/* Original BGR10_XR lowering from graphics/compiler/mfcs.c at 38e8def. */
static nir_def *
reference_rp_xr_half(nir_builder *b, nir_def *v)
{
   return nir_channel(b, nir_unpack_half_2x16(b, nir_pack_half_2x16_split(b, v, nir_imm_float(b, 0))), 0);
}

static bool
reference_rp_xr_instr(nir_builder *b, nir_intrinsic_instr *in, void *arg)
{
   struct rp_xr_lower *x = arg;
   if (in->intrinsic == nir_intrinsic_load_tlb_color_brcm) {
      if (!nir_src_is_const(in->src[0]) || nir_src_as_uint(in->src[0]) != 0)
         return false;
      b->cursor = nir_before_instr(&in->instr);
      unsigned i = nir_intrinsic_component(in);
      nir_def *v = nir_imm_float(b, 1);
      if (i < 3) {
         nir_def *word = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = 0);
         nir_def *n = nir_iand_imm(b, nir_ushr_imm(b, word, 20 - i * 10), 1023);
         /* Exhaustive M5 Max tile reads map codes 1022 and 1023
          * to the same maximum, +1.2509765625 after fp16 conversion. */
         n = nir_umin(b, n, nir_imm_int(b, 1022));
         v = reference_rp_xr_half(b, nir_fmul_imm(b, nir_i2f32(b, nir_iadd_imm(b, n, -384)), 1.0f / 510.0f));
      }
      nir_def_rewrite_uses(&in->def, v);
      nir_instr_remove(&in->instr);
      return true;
   }
   if (in->intrinsic != nir_intrinsic_store_deref)
      return false;
   nir_variable *var = nir_intrinsic_get_var(in, 0);
   if (!var || var->data.mode != nir_var_shader_out || var->data.location != FRAG_RESULT_DATA0)
      return false;
   nir_def *rgba = in->src[1].ssa;
   if (glsl_get_base_type(var->type) != GLSL_TYPE_FLOAT || rgba->num_components < 3 ||
       rgba->bit_size != 32 || (nir_intrinsic_write_mask(in) & 7) != 7) {
      x->invalid = true;
      return false;
   }
   b->cursor = nir_before_instr(&in->instr);
   if (!x->packed) {
      x->packed = nir_variable_create(b->shader, nir_var_shader_out, glsl_uint_type(), "xr_word");
      x->packed->data.location = FRAG_RESULT_DATA0;
   }
   nir_def *word = nir_imm_int(b, 0);
   unsigned keep = 0;
   for (unsigned i = 0; i < 3; i++) {
      const unsigned sh = 20 - 10 * i;
      if (!(x->mask & (8u >> i))) {
         keep |= 1023u << sh;
         continue;
      }
      nir_def *c = reference_rp_xr_half(b, nir_channel(b, rgba, i));
      nir_def *code = nir_fadd_imm(b, nir_fmul_imm(b, c, 510.0f), 384.0f);
      code = nir_fmin(b, nir_fmax(b, code, nir_imm_float(b, 0)), nir_imm_float(b, 1023));
      word = nir_ior(b, word, nir_ishl_imm(b, nir_f2u32(b, nir_fround_even(b, code)), sh));
   }
   if (keep) {
      nir_def *dst = nir_load_tlb_color_brcm(b, 1, 32, nir_imm_int(b, 0), .base = 0, .component = 0);
      word = nir_ior(b, word, nir_iand_imm(b, dst, keep));
   }
   nir_store_var(b, x->packed, word, 1);
   nir_instr_remove(&in->instr);
   return true;
}
