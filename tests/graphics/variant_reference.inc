/* Compute variant preparation from mfcs.c at e9054f9, with the temporary
 * vector in reference_place_tg_buffers sized for NIR_MAX_VEC_COMPONENTS. Include after
 * mfcs.c when comparing serialized shaders or replaying a dispatch. */
/* dispatchThreads: threads past the requested count must not run. */
static void
reference_guard_grid(nir_shader *s)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   nir_cf_list body;
   nir_cf_extract(&body, nir_before_impl(impl), nir_after_impl(impl));
   nir_builder b = nir_builder_at(nir_before_impl(impl));
   nir_def *gid = nir_load_global_invocation_id(&b, 32);
   nir_def *lim = param(&b, PARAM_GRID, 3);
   nir_def *in = nir_iand(&b, nir_iand(&b, nir_ult(&b, nir_channel(&b, gid, 0), nir_channel(&b, lim, 0)),
                                       nir_ult(&b, nir_channel(&b, gid, 1), nir_channel(&b, lim, 1))),
                          nir_ult(&b, nir_channel(&b, gid, 2), nir_channel(&b, lim, 2)));
   nir_push_if(&b, in);
   nir_cf_reinsert(&body, b.cursor);
   nir_pop_if(&b, NULL);
   nir_progress(true, impl, nir_metadata_none);
}

/* Pack 4-byte-aligned 2x16-bit and 4x16-bit shared-memory loads/stores into
 * native 32-bit/64-bit V3D TMU transactions (1 load/store instead of 2 or 4
 * scalar 16-bit TMU round-trips, cutting TMU traffic and address register
 * pressure by 4x on half4 shared caches and imageblocks). */
static bool
reference_pack_16bit_shared_io(nir_builder *b, nir_instr *instr, void *data)
{
   (void)data;
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic == nir_intrinsic_load_shared) {
      if (in->def.bit_size != 16 || (in->def.num_components != 2 && in->def.num_components != 4))
         return false;
      const unsigned align_mul = nir_intrinsic_align_mul(in);
      const unsigned align_off = nir_intrinsic_align_offset(in);
      const unsigned base = nir_intrinsic_base(in);
      if (align_mul < 4u || ((base + align_off) & 3u) != 0u)
         return false;
      const unsigned n32 = in->def.num_components / 2u;
      b->cursor = nir_before_instr(instr);
      nir_def *w = nir_load_shared(b, n32, 32, in->src[0].ssa, .base = base,
                                   .align_mul = align_mul, .align_offset = align_off);
      nir_def *c[4];
      nir_def *w0 = nir_channel(b, w, 0);
      c[0] = nir_unpack_32_2x16_split_x(b, w0);
      c[1] = nir_unpack_32_2x16_split_y(b, w0);
      if (n32 == 2) {
         nir_def *w1 = nir_channel(b, w, 1);
         c[2] = nir_unpack_32_2x16_split_x(b, w1);
         c[3] = nir_unpack_32_2x16_split_y(b, w1);
      }
      nir_def_replace(&in->def, nir_vec(b, c, in->def.num_components));
      return true;
   }
   if (in->intrinsic == nir_intrinsic_store_shared) {
      nir_def *val = in->src[0].ssa;
      if (val->bit_size != 16 || (val->num_components != 2 && val->num_components != 4))
         return false;
      if (nir_intrinsic_write_mask(in) != nir_component_mask(val->num_components))
         return false;
      const unsigned align_mul = nir_intrinsic_align_mul(in);
      const unsigned align_off = nir_intrinsic_align_offset(in);
      const unsigned base = nir_intrinsic_base(in);
      if (align_mul < 4u || ((base + align_off) & 3u) != 0u)
         return false;
      const unsigned n32 = val->num_components / 2u;
      b->cursor = nir_before_instr(instr);
      nir_def *w0 = nir_pack_32_2x16_split(b, nir_channel(b, val, 0), nir_channel(b, val, 1));
      nir_def *packed = n32 == 2
         ? nir_vec2(b, w0, nir_pack_32_2x16_split(b, nir_channel(b, val, 2), nir_channel(b, val, 3)))
         : w0;
      nir_store_shared(b, packed, in->src[1].ssa, .base = base,
                       .write_mask = nir_component_mask(n32),
                       .align_mul = align_mul, .align_offset = align_off);
      nir_instr_remove(instr);
      return true;
   }
   return false;
}

static bool
reference_place_tg_buffers(nir_builder *b, nir_instr *instr, void *data)
{
   struct tg_place *tp = data;
   if (instr->type != nir_instr_type_intrinsic)
      return false;
   nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
   if (in->intrinsic != nir_intrinsic_load_ubo || in->def.bit_size != 32 || !nir_src_is_const(in->src[0]) ||
       nir_src_as_uint(in->src[0]) != MFCS_PARAM_UBO)
      return false;
   /* (the only other reads of the parameter block are mfcs's own texture parameters) */
   if (!nir_src_is_const(in->src[1]))
      return false;
   const uint64_t o = nir_src_as_uint(in->src[1]);
   if (o + 4u * in->def.num_components <= CS_PARAM_TG || o >= CS_PARAM_TG + 4u * MFCS_MAX_TG_BUFFERS)
      return false;
   if (o < CS_PARAM_TG || (o - CS_PARAM_TG) % 4u || o + 4u * in->def.num_components > CS_PARAM_TG + 4u * MFCS_MAX_TG_BUFFERS) {
      tp->left++;
      return false;
   }
   b->cursor = nir_before_instr(instr);
   nir_def *c[NIR_MAX_VEC_COMPONENTS];
   for (unsigned i = 0; i < in->def.num_components; i++)
      c[i] = nir_imm_int(b, (int)tp->layout.offsets[(o - CS_PARAM_TG) / 4u + i]);
   nir_def_replace(&in->def, nir_vec(b, c, in->def.num_components));
   return true;
}

/* A partial group's variant answers in whole groups, like a guarded one: they set how far apart the groups
 * are, and the thread's index matches threads_per_threadgroup.
 * Unlike Apple: its GPUs give threads_per_threadgroup and the index by the partial group's own size. */
static bool
reference_lower_partial_group(nir_builder *b, nir_intrinsic_instr *in, void *data)
{
   const uint32_t *whole = data;
   const bool index = in->intrinsic == nir_intrinsic_load_local_invocation_index;
   if (!index && in->intrinsic != nir_intrinsic_load_global_invocation_id)
      return false;
   b->cursor = nir_before_instr(&in->instr);
   nir_def *id = nir_load_local_invocation_id(b);
   if (index) {
      nir_def *row = nir_iadd(b, nir_imul_imm(b, nir_channel(b, id, 2), whole[1]), nir_channel(b, id, 1));
      id = nir_iadd(b, nir_imul_imm(b, row, whole[0]), nir_channel(b, id, 0));
   } else {
      nir_def *size = nir_imm_ivec3(b, (int)whole[0], (int)whole[1], (int)whole[2]);
      id = nir_iadd(b, nir_imul(b, nir_load_workgroup_id(b), size), id);
   }
   nir_def_replace(&in->def, nir_u2uN(b, id, in->def.bit_size));
   return true;
}

struct variant *
pectin_variant_reference(struct mfcs_pipeline *p, const struct variant_key *key, char *err, size_t err_size,
                         nir_shader **capture, uint32_t *mask)
{
   for (struct variant *v = p->variants; v; v = v->next)
      if (!memcmp(&v->key, key, sizeof(*key))) {
         if (!v->ok)
            snprintf(err, err_size, "%s: this binding/threadgroup combination failed to compile earlier", p->name);
         return v->ok ? v : NULL;
      }
   const uint64_t lower_start = mf_perf_now_ns();
   struct variant *v = calloc(1, sizeof(*v));
   if (!v)
      return NULL;
   v->key = *key;
   v->next = p->variants;
   p->variants = v;
   p->nvariants++;

   nir_shader *s = nir_shader_clone(NULL, p->tmpl);
   NIR_PASS(_, s, nir_lower_returns);
   uint32_t tex32 = 0, exact_mem = 0;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES && t < 32; t++)
      if ((p->exact_tex_mask & (1u << t)) && key->tex_fmt[t] && tmu_inexact_format(pectin_texture_slot(key->tex_fmt[t])))
         exact_mem |= 1u << t;
   struct lower_ctx lc = {
      .tex_fmt = key->tex_fmt,
      .tex_swz = key->tex_swz,
      .smp = key->smp,
      .units = v->units,
      .fetches = &v->fetches,
      .nunits = &v->nunits,
      .tex32 = &tex32,
      .tmu_forbidden_mask = p->usage.tex_write_mask | exact_mem | key->raster_reads,
      .max_units = MF_CS_MAX_TEXTURES,
      .ib_w = key->ib_w,
      .ib_h = key->ib_h,
      .local = { key->whole[0], key->whole[1], key->whole[2] },
      .err = err,
      .err_size = err_size,
   };
   NIR_PASS(_, s, nir_shader_instructions_pass, lower_instr, nir_metadata_none, &lc);
   if (lc.failed) {
      ralloc_free(s);
      logf_("mfcs: %s: %s", p->name, err);
      return NULL;
   }
   if (memcmp(key->local, key->whole, sizeof(key->local)))
      NIR_PASS(_, s, nir_shader_intrinsics_pass, reference_lower_partial_group, nir_metadata_control_flow,
               (void *)key->whole);
   if (p->info.imageblock_pixel_bytes && key->ib_w && key->ib_h) {
      s->info.shared_size = pectin_image_end(p->info.imageblock_shared_base, key->ib_w, key->ib_h,
                                              p->info.imageblock_pixel_bytes);
   }
   if (lc.has_ib_flush && !key->bounded) {
      /* Clean up trivial path_conditional phis and dead derefs left by
       * nir_lower_goto_ifs so uniform `if (tid == 0)` guards expose cleanly. */
      bool progress;
      do {
         progress = false;
         NIR_PASS(progress, s, nir_opt_remove_phis);
         NIR_PASS(progress, s, nir_opt_constant_folding);
         NIR_PASS(progress, s, nir_opt_dead_cf);
         NIR_PASS(progress, s, nir_opt_dce);
      } while (progress);
      NIR_PASS(_, s, nir_remove_dead_variables, nir_var_function_temp, NULL);
      hoist_imageblock_flushes(s, key->local);
   }
   if (key->bounded && !key->coarsened)
      reference_guard_grid(s);
   if (key->coarsened) {
      if (!coarsen_workgroup(s, key->local)) {
         snprintf(err, err_size, "%s: workgroup coarsening failed (local %ux%ux%u)", p->name,
                  key->local[0], key->local[1], key->local[2]);
         ralloc_free(s);
         logf_("mfcs: %s", err);
         return NULL;
      }
      s->info.workgroup_size[0] = V3D_MAX_WG;
      s->info.workgroup_size[1] = 1;
      s->info.workgroup_size[2] = 1;
   } else {
      s->info.workgroup_size[0] = key->local[0];
      s->info.workgroup_size[1] = key->local[1];
      s->info.workgroup_size[2] = key->local[2];
   }
   if (lc.has_ib_flush) {
      const uint32_t phys_wg = s->info.workgroup_size[0] * s->info.workgroup_size[1] * s->info.workgroup_size[2];
      if (!lower_imageblock_flushes(s, &lc, phys_wg, p->info.imageblock_shared_base, p->info.imageblock_pixel_bytes)) {
         ralloc_free(s);
         logf_("mfcs: %s: %s", p->name, err);
         return NULL;
      }
   }
   if (p->info.tg_buffer_mask) {
      /* [[threadgroup(n)]] buffers: after all of the kernel's own threadgroup memory (globals,
       * imageblock, flush mailbox), in index order, at the lengths this variant is for */
      struct tg_place tp = { .layout = pectin_cs_place(s->info.shared_size, key->tg_len) };
      s->info.shared_size = tp.layout.total;
      s->info.shared_memory_explicit_layout = true;
      NIR_PASS(_, s, nir_shader_instructions_pass, reference_place_tg_buffers, nir_metadata_control_flow, &tp);
      if (tp.left) {
         snprintf(err, err_size, "%s: a threadgroup buffer offset was not resolved", p->name);
         ralloc_free(s);
         logf_("mfcs: %s", err);
         return NULL;
      }
   }
   if (s->info.shared_size > 0)
      NIR_PASS(_, s, nir_shader_instructions_pass, reference_pack_16bit_shared_io, nir_metadata_control_flow, NULL);
   s->info.num_textures = v->nunits;
   s->info.num_images = 0;
   s->info.workgroup_size_variable = false;
   nir_validate_shader(s, "mfcs");
   v->uneven = cs_has_uneven_loop(p->tmpl);
   mf_perf_record_setup(0, mf_perf_now_ns() - lower_start);
   /* Hand the original shader and mask to the same Rust serializer used
    * for the port. A cache hit must never reach this point. */
   if (!capture || *capture)
      abort();
   *capture = s;
   *mask = tex32;
   v->ok = true;
   logf_("mfcs: %s variant #%u: local %ux%ux%u%s%s (ib %ux%u, shared %u B, tmu %u) -> %u QPU instructions%s",
         p->name, p->nvariants, key->local[0], key->local[1], key->local[2],
         key->bounded ? " bounded" : "", key->coarsened ? " coarsened" : "",
         key->ib_w, key->ib_h, v->cp.shared_size, v->nunits, v->cp.cs.qpu_count, v->uneven ? ", uneven loops" : "");
   return v;
}
