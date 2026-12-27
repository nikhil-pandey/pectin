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
