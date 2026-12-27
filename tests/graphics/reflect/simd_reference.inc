/* Subgroup lowering from graphics/compiler/air2nir.c at 58bfa93
 * with the floating-point width guards.
 * The fixture supplies the cached definitions, renames the context and
 * records failure categories in place of formatting diagnostics. */
static unsigned
result_bits(LLVMTypeRef t)
{
   unsigned n, bits;
   bool f;
   return type_shape(t, &n, &bits, &f) ? bits : 32;
}

/* Widen narrow (16-bit / 8-bit) values to 32-bit for V3D subgroup shuffles/reductions
 * (V3D vir_SHUFFLE operates on 32-bit registers) and narrow back after. */
static nir_def *
subgroup_widen(nir_builder *b, nir_def *v, bool is_float, bool is_signed)
{
   if (v->bit_size == 32 || v->bit_size == 1)
      return v;
   if (is_float)
      return nir_f2f32(b, v);
   return is_signed ? nir_i2i32(b, v) : nir_u2u32(b, v);
}

static nir_def *
subgroup_narrow(nir_builder *b, nir_def *v, unsigned orig_bits, bool is_float, bool is_signed)
{
   if (orig_bits == 32 || orig_bits == 1 || v->bit_size == orig_bits)
      return v;
   if (is_float)
      return nir_f2fN(b, v, orig_bits);
   return is_signed ? nir_i2iN(b, v, orig_bits) : nir_u2uN(b, v, orig_bits);
}

/* Parse the scalar kind (float / signed / unsigned) from an AIR SIMD suffix
 * such as ".f32", ".v3f32", ".v4f16", ".s.i32", ".u.i32", ".s.v4i16". */
static void
simd_type_flags(const char *suffix, bool *is_float, bool *is_signed)
{
   *is_float = strchr(suffix, 'f') != NULL;
   *is_signed = !*is_float && (starts(suffix, ".s.") || strstr(suffix, ".s.") != NULL);
}

/* AIR suffixes can disagree with operand types. Mesa has no 8-bit
 * float conversion. Predicates bypass floating-point conversion. */
static bool
simd_float_width(const nir_def *v)
{
   return v->bit_size == 1 || v->bit_size == 16 || v->bit_size == 32 || v->bit_size == 64;
}

/* Emit a subgroup shuffle over a scalar or vector (32-bit lane registers on V3D). */
static nir_def *
emit_simd_shuffle(nir_builder *b, nir_def *val, nir_def *lane_idx, bool is_float)
{
   const unsigned orig_bits = val->bit_size;
   nir_def *w = subgroup_widen(b, val, is_float, false);
   nir_def *idx = nir_u2u32(b, lane_idx);
   nir_def *res;
   if (w->num_components == 1) {
      res = nir_shuffle(b, w, idx);
   } else {
      nir_def *comps[16];
      for (unsigned i = 0; i < w->num_components; i++)
         comps[i] = nir_shuffle(b, nir_channel(b, w, i), idx);
      res = nir_vec(b, comps, w->num_components);
   }
   return subgroup_narrow(b, res, orig_bits, is_float, false);
}

/* ---- 32-wide SIMD-groups (tile functions) ----------------------------------------------
 * A tile function runs in a render pipeline, which has no threadExecutionWidth: code written
 * for Apple's GPUs relies on their SIMD-groups of 32 threads (QuartzCore's tile_simd_blur_*
 * reads a 32-pixel row per SIMD-group and fills from 32 pixels on; tile_average_luma writes 8
 * partial sums per 256-thread threadgroup). V3D's QPUs are 16 wide, so for these kernels a
 * SIMD-group is emulated: lane l of SIMD-group g is local invocation 32g + l, and values cross
 * lanes through threadgroup memory behind a threadgroup barrier. That needs every thread of
 * the threadgroup to reach the operation (checked on the AIR's control flow, else the kernel
 * is refused with the reason); a value defined where all threads pass once is published there,
 * once, so the operations on it (a blur's taps in a loop) need no barrier of their own. Quad
 * operations stay on the hardware (a quad is 4 aligned lanes of a 16-lane QPU too). */
#define S32_MAX_THREADS 1024u   /* the largest threadgroup mfcs runs (MFCS_MAX_COARSEN_WG) */
#define S32_MAX_SCRATCH (48u * 1024u)

static nir_def *
s32_local_index(nir_builder *b)
{
   return nir_load_local_invocation_index(b);
}

/* 32-bit lanes of a value for threadgroup memory (booleans as 0/1) */
static nir_def *
s32_widen(nir_builder *b, nir_def *v, bool is_float, bool is_signed)
{
   if (v->bit_size == 1)
      return nir_b2i32(b, v);
   return subgroup_widen(b, v, is_float, is_signed);
}

static nir_def *
s32_narrow(nir_builder *b, nir_def *v, unsigned bits, bool is_float, bool is_signed)
{
   if (bits == 1)
      return nir_ine_imm(b, v, 0);
   return subgroup_narrow(b, v, bits, is_float, is_signed);
}

static void
s32_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}

/* Each thread's value of 'lv' (its translation 'v') in threadgroup memory, slot = local
 * invocation index; *trail: the caller must end with a barrier (the slot is written again
 * when the operation runs again). 0 if the operation cannot be emulated (c->failed). */
static bool
s32_publish(struct simd_context *c, LLVMValueRef inst, LLVMValueRef lv, nir_def *v, bool is_float, bool is_signed,
            uint32_t *off, bool *trail)
{
   nir_builder *b = &c->b;
   *trail = false;
   for (unsigned i = 0; i < c->tile.count; i++) {
      if (c->tile.published[i].def == v && c->tile.published[i].is_float == is_float) {
         *off = c->tile.published[i].offset;
         return true;
      }
   }
   const unsigned ncomp = v->num_components;
   const uint32_t o = (b->shader->info.shared_size + 15u) & ~15u;
   if (c->tile.scratch + S32_MAX_THREADS * 4u * ncomp > S32_MAX_SCRATCH) {
      simd_fail(c, MF_SIMD_SCRATCH);
      return false;
   }
   c->tile.scratch += S32_MAX_THREADS * 4u * ncomp;
   b->shader->info.shared_size = o + S32_MAX_THREADS * 4u * ncomp;
   *off = o;
   /* where every thread passes once and the value is defined: published there, for all uses */
   bool hoist = false, cyc = false;
   nir_instr *at = nir_def_instr(v);
   if (LLVMIsAInstruction(lv)) {
      LLVMBasicBlockRef db = LLVMGetInstructionParent(lv);
      struct hash_entry *he = _mesa_hash_table_search(c->blocks, db);
      const struct simd_block *ab = he ? he->data : NULL;
      hoist = ab && at->block == ab->block && mf_air_block_uniform(db, c->tile.uniform_args, &cyc) && !cyc;
   } else {
      hoist = at->block == nir_start_block(b->impl);
   }
   const nir_cursor saved = b->cursor;
   if (hoist) {
      b->cursor = at->type == nir_instr_type_phi ? nir_after_phis(at->block) : nir_after_instr(at);
   } else {
      if (!mf_air_block_uniform(LLVMGetInstructionParent(inst), c->tile.uniform_args, &cyc)) {
         simd_fail(c, MF_SIMD_DIVERGENT);
         return false;
      }
      *trail = true;
   }
   nir_def *w = s32_widen(b, v, is_float, is_signed);
   nir_store_shared(b, w, nir_iadd_imm(b, nir_imul_imm(b, s32_local_index(b), 4u * ncomp), o),
                    .write_mask = (1u << ncomp) - 1u, .align_mul = 4, .align_offset = 0);
   s32_barrier(b);
   if (hoist) {
      b->cursor = saved;
      if (c->tile.count < ARRAY_SIZE(c->tile.published))
         c->tile.published[c->tile.count++] = (struct mf_air_publication){ v, o, is_float };
   }
   return true;
}

/* lane 'idx' (0..31) of this thread's SIMD-group: its published value */
static nir_def *
s32_lane_value(nir_builder *b, uint32_t off, unsigned ncomp, nir_def *idx)
{
   nir_def *base = nir_iand_imm(b, s32_local_index(b), ~31u);
   nir_def *slot = nir_iadd(b, base, nir_iand_imm(b, idx, 31u));
   return nir_load_shared(b, ncomp, 32, nir_iadd_imm(b, nir_imul_imm(b, slot, 4u * ncomp), off),
                          .align_mul = 4, .align_offset = 0);
}

static bool
emit_simd32_call(struct simd_context *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   nir_builder *b = &c->b;
   if (starts(name, "air.get_simdgroup_size.")) {
      simd_set_def(c, inst, nir_imm_intN_t(b, 32, result_bits(LLVMTypeOf(inst))));
      return true;
   }
   if (starts(name, "air.simdgroup.barrier")) {
      /* the 32 threads of a SIMD-group are two QPU threads here */
      bool cyc;
      if (!mf_air_block_uniform(LLVMGetInstructionParent(inst), c->tile.uniform_args, &cyc)) {
         simd_fail(c, MF_SIMD_BARRIER);
         return true;
      }
      nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
                  .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared | nir_var_mem_ssbo);
      return true;
   }
   if (!starts(name, "air.simd_"))
      return false;   /* quad_* and everything else: as for any kernel */
   const char *base = name + 9;
   nir_def *lane = nir_iand_imm(b, s32_local_index(b), 31u);
   if (!strcmp(name, "air.simd_is_first")) {
      simd_set_def(c, inst, nir_ieq_imm(b, lane, 0));
      return true;
   }
   const char *dot = strchr(base, '.');
   bool is_float = false, is_signed = false;
   if (dot)
      simd_type_flags(dot, &is_float, &is_signed);
   LLVMValueRef lv = nargs ? LLVMGetOperand(inst, 0) : NULL;
   nir_def *v = lv ? simd_getd(c, lv) : NULL;
   if (c->failed || !v)
      return true;
   const unsigned bits = v->bit_size, ncomp = v->num_components;
   uint32_t off = 0;
   bool trail = false;
   nir_def *res = NULL;
   const bool vote_any = !strcmp(name, "air.simd_any"), vote_all = !strcmp(name, "air.simd_all");
   const bool ballot = starts(name, "air.simd_ballot.");
   if (vote_any || vote_all || ballot) {
      if (!s32_publish(c, inst, lv, v, false, false, &off, &trail))
         return true;
      nir_def *acc = nir_imm_int(b, vote_all ? 1 : 0);
      for (unsigned j = 0; j < 32; j++) {
         nir_def *x = nir_ine_imm(b, s32_lane_value(b, off, 1, nir_imm_int(b, j)), 0);
         if (ballot)
            acc = nir_ior(b, acc, nir_bcsel(b, x, nir_imm_int(b, (int)(1u << j)), nir_imm_int(b, 0)));
         else
            acc = vote_all ? nir_iand(b, acc, nir_b2i32(b, x)) : nir_ior(b, acc, nir_b2i32(b, x));
      }
      res = ballot ? nir_u2uN(b, acc, result_bits(LLVMTypeOf(inst))) : nir_ine_imm(b, acc, 0);
   } else {
      if (is_float && !simd_float_width(v)) {
         simd_fail(c, MF_SIMD_UNSUPPORTED);
         return true;
      }
      const bool incl = starts(base, "prefix_inclusive_"), excl = starts(base, "prefix_exclusive_");
      const char *red = incl || excl ? base + 17 : base;
      nir_op rop = nir_num_opcodes;
      if (starts(red, "sum."))
         rop = is_float ? nir_op_fadd : nir_op_iadd;
      else if (starts(red, "product."))
         rop = is_float ? nir_op_fmul : nir_op_imul;
      else if (starts(red, "min."))
         rop = is_float ? nir_op_fmin : is_signed ? nir_op_imin : nir_op_umin;
      else if (starts(red, "max."))
         rop = is_float ? nir_op_fmax : is_signed ? nir_op_imax : nir_op_umax;
      else if (starts(red, "and."))
         rop = nir_op_iand;
      else if (starts(red, "or."))
         rop = nir_op_ior;
      else if (starts(red, "xor."))
         rop = nir_op_ixor;
      if (rop != nir_num_opcodes) {
         /* in lane order 0..31 */
         if (!s32_publish(c, inst, lv, v, is_float, is_signed, &off, &trail))
            return true;
         nir_def *acc = NULL;
         for (unsigned j = 0; j < 32; j++) {
            nir_def *x = s32_lane_value(b, off, ncomp, nir_imm_int(b, j));
            if (incl || excl) {
               nir_def *take = incl ? nir_uge_imm(b, lane, j) : nir_ult(b, nir_imm_int(b, j), lane);
               nir_def *id = nir_imm_zero(b, ncomp, 32);
               if (rop == nir_op_fmul)
                  id = nir_imm_floatN_t(b, 1.0, 32);
               else if (rop == nir_op_imul)
                  id = nir_imm_int(b, 1);
               else if (rop == nir_op_fmin)
                  id = nir_imm_float(b, INFINITY);
               else if (rop == nir_op_fmax)
                  id = nir_imm_float(b, -INFINITY);
               else if (rop == nir_op_imin)
                  id = nir_imm_int(b, INT32_MAX);
               else if (rop == nir_op_imax)
                  id = nir_imm_int(b, INT32_MIN);
               else if (rop == nir_op_umin || rop == nir_op_iand)
                  id = nir_imm_int(b, -1);
               if (id->num_components != ncomp)
                  id = nir_replicate(b, id, ncomp);
               x = nir_bcsel(b, take, x, id);
            }
            acc = acc ? nir_build_alu2(b, rop, acc, x) : x;
         }
         if (excl && !acc)
            acc = nir_imm_zero(b, ncomp, 32);
         res = s32_narrow(b, acc, bits, is_float, is_signed);
      } else if (starts(base, "broadcast_first.") && nargs == 1) {
         if (!s32_publish(c, inst, lv, v, is_float, is_signed, &off, &trail))
            return true;
         res = s32_narrow(b, s32_lane_value(b, off, ncomp, nir_imm_int(b, 0)), bits, is_float, is_signed);
      } else if ((starts(base, "broadcast.") || starts(base, "shuffle.") || starts(base, "shuffle_down.") ||
                  starts(base, "shuffle_up.") || starts(base, "shuffle_xor.")) && nargs == 2) {
         nir_def *arg = nir_u2u32(b, simd_getd(c, LLVMGetOperand(inst, 1)));
         if (c->failed || !s32_publish(c, inst, lv, v, is_float, is_signed, &off, &trail))
            return true;
         nir_def *t, *keep = NULL;
         if (starts(base, "shuffle_xor."))
            t = nir_ixor(b, lane, arg);
         else if (starts(base, "shuffle_down.")) {
            t = nir_iadd(b, lane, arg);
            keep = nir_uge_imm(b, t, 32);   /* the upper lanes keep their value */
         } else if (starts(base, "shuffle_up.")) {
            keep = nir_ult(b, lane, arg);
            t = nir_isub(b, lane, arg);
         } else
            t = arg;
         res = s32_narrow(b, s32_lane_value(b, off, ncomp, t), bits, is_float, is_signed);
         if (keep)
            res = nir_bcsel(b, keep, v, res);
      } else if ((starts(base, "shuffle_and_fill_down.") || starts(base, "shuffle_and_fill_up.")) && nargs == 4) {
         /* (data, filling_data, delta, modulo): within each modulo-lane segment */
         LLVMValueRef lf = LLVMGetOperand(inst, 1);
         nir_def *fill = simd_getd(c, lf);
         if (is_float && !simd_float_width(fill)) {
            simd_fail(c, MF_SIMD_UNSUPPORTED);
            return true;
         }
         nir_def *delta = nir_u2u32(b, simd_getd(c, LLVMGetOperand(inst, 2)));
         nir_def *mod = nir_u2u32(b, simd_getd(c, LLVMGetOperand(inst, 3)));
         uint32_t foff = 0;
         bool ftrail = false;
         if (c->failed || !s32_publish(c, inst, lv, v, is_float, is_signed, &off, &trail) ||
             !s32_publish(c, inst, lf, fill, is_float, is_signed, &foff, &ftrail))
            return true;
         trail = trail || ftrail;
         mod = nir_umin(b, nir_umax(b, mod, nir_imm_int(b, 1)), nir_imm_int(b, 32));
         nir_def *mask = nir_iadd_imm(b, mod, -1);
         nir_def *local = nir_iand(b, lane, mask);
         nir_def *seg = nir_isub(b, lane, local);
         nir_def *use_fill, *src, *fsrc;
         if (starts(base, "shuffle_and_fill_down.")) {
            nir_def *sh = nir_iadd(b, local, delta);
            use_fill = nir_uge(b, sh, mod);
            src = nir_iadd(b, seg, nir_iand(b, sh, mask));
            fsrc = nir_iadd(b, seg, nir_iand(b, nir_isub(b, sh, mod), mask));
         } else {
            use_fill = nir_ult(b, local, delta);
            src = nir_iadd(b, seg, nir_iand(b, nir_isub(b, local, delta), mask));
            fsrc = nir_iadd(b, seg, nir_iand(b, nir_iadd(b, nir_isub(b, local, delta), mod), mask));
         }
         nir_def *d = s32_lane_value(b, off, ncomp, src), *f = s32_lane_value(b, foff, ncomp, fsrc);
         res = s32_narrow(b, nir_bcsel(b, use_fill, f, d), bits, is_float, is_signed);
      } else {
         simd_fail(c, MF_SIMD_UNSUPPORTED);
         return true;
      }
   }
   if (trail)
      s32_barrier(b);   /* nobody writes the slots again before all have read them */
   simd_set_def(c, inst, res);
   return true;
}

static bool
emit_simd_call(struct simd_context *c, LLVMValueRef inst, const char *name, unsigned nargs)
{
   nir_builder *b = &c->b;
   if (c->simd32 && emit_simd32_call(c, inst, name, nargs))
      return true;
   if (starts(name, "air.simdgroup.barrier")) {
      /* All 16 lanes of a V3D subgroup execute in lockstep: flush TMU memory
       * ordering without emitting a workgroup-wide TSY execution barrier
       * (which would deadlock if subgroups diverge). */
      nir_barrier(b, .execution_scope = SCOPE_NONE, .memory_scope = SCOPE_SUBGROUP,
                  .memory_semantics = NIR_MEMORY_ACQ_REL,
                  .memory_modes = nir_var_mem_shared | nir_var_mem_ssbo);
      return true;
   }
   if (starts(name, "air.get_simdgroup_size.")) {
      c->has_subgroups = true;
      simd_set_def(c, inst, nir_u2uN(b, nir_load_subgroup_size(b), result_bits(LLVMTypeOf(inst))));
      return true;
   }
   if (!starts(name, "air.simd_") && !starts(name, "air.quad_"))
      return false;

   c->has_subgroups = true;
   if (!strcmp(name, "air.simd_is_first")) {
      simd_set_def(c, inst, nir_elect(b, 1));
      return true;
   }
   if (!strcmp(name, "air.simd_any")) {
      nir_def *x = simd_getd(c, LLVMGetOperand(inst, 0));
      if (!c->failed)
         simd_set_def(c, inst, nir_vote_any(b, 1, x));
      return true;
   }
   if (!strcmp(name, "air.simd_all")) {
      nir_def *x = simd_getd(c, LLVMGetOperand(inst, 0));
      if (!c->failed)
         simd_set_def(c, inst, nir_vote_all(b, 1, x));
      return true;
   }
   if (starts(name, "air.simd_ballot.")) {
      nir_def *x = simd_getd(c, LLVMGetOperand(inst, 0));
      if (!c->failed) {
         /* V3D subgroup width is 16; fits in 32-bit ballot (type_shape narrows i64 -> i32). */
         nir_def *bal = nir_ballot(b, 1, 32, x);
         simd_set_def(c, inst, nir_u2uN(b, bal, result_bits(LLVMTypeOf(inst))));
      }
      return true;
   }

   /* Reductions and prefix scans: sum, product, min, max, and, or, xor */
   const char *opname = name + 4; /* after "air." */
   bool is_quad = starts(opname, "quad_");
   const char *base = is_quad ? opname + 5 : opname + 5; /* skip "simd_" or "quad_" */

   /* Determine reduction / scan kind */
   nir_intrinsic_op scan_kind = nir_intrinsic_reduce;
   const char *red_tail = NULL;
   if (!is_quad && starts(base, "prefix_exclusive_")) {
      scan_kind = nir_intrinsic_exclusive_scan;
      red_tail = base + 17;
   } else if (!is_quad && starts(base, "prefix_inclusive_")) {
      scan_kind = nir_intrinsic_inclusive_scan;
      red_tail = base + 17;
   } else if (starts(base, "sum.") || starts(base, "product.") || starts(base, "min.") ||
              starts(base, "max.") || starts(base, "and.") || starts(base, "or.") ||
              starts(base, "xor.")) {
      scan_kind = nir_intrinsic_reduce;
      red_tail = base;
   }
   if (red_tail) {
      const char *dot = strchr(red_tail, '.');
      if (!dot || nargs < 1)
         return false;
      nir_def *val = simd_getd(c, LLVMGetOperand(inst, 0));
      if (c->failed)
         return true;
      bool is_float = false, is_signed = false;
      simd_type_flags(dot, &is_float, &is_signed);
      if (is_float && !simd_float_width(val))
         return false;
      nir_op rop = nir_num_opcodes;
      if (starts(red_tail, "sum."))
         rop = is_float ? nir_op_fadd : nir_op_iadd;
      else if (starts(red_tail, "product."))
         rop = is_float ? nir_op_fmul : nir_op_imul;
      else if (starts(red_tail, "min."))
         rop = is_float ? nir_op_fmin : is_signed ? nir_op_imin : nir_op_umin;
      else if (starts(red_tail, "max."))
         rop = is_float ? nir_op_fmax : is_signed ? nir_op_imax : nir_op_umax;
      else if (starts(red_tail, "and."))
         rop = nir_op_iand;
      else if (starts(red_tail, "or."))
         rop = nir_op_ior;
      else if (starts(red_tail, "xor."))
         rop = nir_op_ixor;
      if (rop == nir_num_opcodes)
         return false;

      const unsigned orig_bits = val->bit_size;
      nir_def *w = subgroup_widen(b, val, is_float, is_signed);
      unsigned cluster = is_quad ? 4 : 0;
      nir_def *res;
      if (scan_kind == nir_intrinsic_reduce)
         res = nir_reduce(b, w, .reduction_op = rop, .cluster_size = cluster);
      else if (scan_kind == nir_intrinsic_exclusive_scan)
         res = nir_exclusive_scan(b, w, .reduction_op = rop);
      else
         res = nir_inclusive_scan(b, w, .reduction_op = rop);
      simd_set_def(c, inst, subgroup_narrow(b, res, orig_bits, is_float, is_signed));
      return true;
   }

   /* Broadcasts and shuffles */
   if (starts(base, "broadcast_first.") && nargs == 1) {
      nir_def *val = simd_getd(c, LLVMGetOperand(inst, 0));
      if (c->failed)
         return true;
      bool is_float = false, is_signed = false;
      simd_type_flags(strchr(base, '.'), &is_float, &is_signed);
      if (is_float && !simd_float_width(val))
         return false;
      const unsigned orig_bits = val->bit_size;
      nir_def *w = subgroup_widen(b, val, is_float, is_signed);
      nir_def *res;
      if (w->num_components == 1) {
         res = nir_read_first_invocation(b, w);
      } else {
         nir_def *comps[16];
         for (unsigned i = 0; i < w->num_components; i++)
            comps[i] = nir_read_first_invocation(b, nir_channel(b, w, i));
         res = nir_vec(b, comps, w->num_components);
      }
      simd_set_def(c, inst, subgroup_narrow(b, res, orig_bits, is_float, is_signed));
      return true;
   }
   if ((starts(base, "broadcast.") || starts(base, "shuffle.") ||
        starts(base, "shuffle_down.") || starts(base, "shuffle_up.") ||
        starts(base, "shuffle_xor.")) && nargs == 2) {
      nir_def *val = simd_getd(c, LLVMGetOperand(inst, 0));
      nir_def *arg = simd_getd(c, LLVMGetOperand(inst, 1));
      if (c->failed)
         return true;
      bool is_float = false, is_signed = false;
      simd_type_flags(strchr(base, '.'), &is_float, &is_signed);
      if (is_float && !simd_float_width(val))
         return false;
      nir_def *arg32 = nir_u2u32(b, arg);
      if (!is_quad) {
         // Let V3D perform relative indexing and scalarize vector shuffles.
         nir_def *w = subgroup_widen(b, val, is_float, false);
         nir_def *result;
         if (starts(base, "shuffle_xor."))
            result = nir_shuffle_xor(b, w, arg32);
         else if (starts(base, "shuffle_down."))
            result = nir_shuffle_down(b, w, arg32);
         else if (starts(base, "shuffle_up."))
            result = nir_shuffle_up(b, w, arg32);
         else
            result = nir_shuffle(b, w, arg32);
         simd_set_def(c, inst, subgroup_narrow(b, result, val->bit_size, is_float, false));
         return true;
      }
      // A quad wraps within its four lanes, including on a larger SIMD group.
      nir_def *lane = nir_load_subgroup_invocation(b);
      nir_def *qbase = nir_iand_imm(b, lane, ~3u);
      nir_def *qidx = arg32;
      if (starts(base, "shuffle_xor."))
         qidx = nir_ixor(b, lane, arg32);
      else if (starts(base, "shuffle_down."))
         qidx = nir_iadd(b, lane, arg32);
      else if (starts(base, "shuffle_up."))
         qidx = nir_isub(b, lane, arg32);
      nir_def *target = nir_ior(b, qbase, nir_iand_imm(b, qidx, 3u));
      simd_set_def(c, inst, emit_simd_shuffle(b, val, target, is_float));
      return true;
   }
   if (!is_quad && (starts(base, "shuffle_and_fill_down.") || starts(base, "shuffle_and_fill_up.")) &&
       nargs == 4) {
      /* simd_shuffle_and_fill_{down,up}(data, filling_data, delta, modulo) */
      nir_def *data = simd_getd(c, LLVMGetOperand(inst, 0));
      nir_def *fill = simd_getd(c, LLVMGetOperand(inst, 1));
      bool is_float = false, is_signed = false;
      simd_type_flags(strchr(base, '.'), &is_float, &is_signed);
      if (is_float && (!simd_float_width(data) || !simd_float_width(fill)))
         return false;
      nir_def *delta = nir_u2u32(b, simd_getd(c, LLVMGetOperand(inst, 2)));
      nir_def *mod = nir_u2u32(b, simd_getd(c, LLVMGetOperand(inst, 3)));
      if (c->failed)
         return true;
      nir_def *lane = nir_load_subgroup_invocation(b);
      /* modulo is always a power of 2 in Metal (2, 4, 8, 16, 32); clamp to subgroup size 16 */
      mod = nir_umin(b, mod, nir_imm_int(b, 16));
      nir_def *mask = nir_iadd_imm(b, mod, -1);
      nir_def *local = nir_iand(b, lane, mask);
      nir_def *chunk_base = nir_isub(b, lane, local);
      nir_def *use_fill, *src_lane, *fill_lane;
      if (starts(base, "shuffle_and_fill_down.")) {
         nir_def *shifted = nir_iadd(b, local, delta);
         use_fill = nir_uge(b, shifted, mod);
         src_lane = nir_iadd(b, chunk_base, nir_iand(b, shifted, mask));
         fill_lane = nir_iadd(b, chunk_base, nir_iand(b, nir_isub(b, shifted, mod), mask));
      } else {
         use_fill = nir_ult(b, local, delta);
         src_lane = nir_iadd(b, chunk_base, nir_iand(b, nir_isub(b, local, delta), mask));
         fill_lane = nir_iadd(b, chunk_base, nir_iand(b, nir_iadd(b, nir_isub(b, local, delta), mod), mask));
      }
      nir_def *from_data = emit_simd_shuffle(b, data, src_lane, is_float);
      nir_def *from_fill = emit_simd_shuffle(b, fill, fill_lane, is_float);
      simd_set_def(c, inst, nir_bcsel(b, use_fill, from_fill, from_data));
      return true;
   }
   return false;
}
