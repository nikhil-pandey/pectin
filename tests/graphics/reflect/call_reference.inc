/* Arithmetic dispatch from graphics/compiler/air2nir.c at 802c3b6.
 * The fixture supplies the operands and records the returned and stored values. */
static void
reference_arithmetic_call(struct call_context *c, LLVMValueRef inst)
{
   nir_builder *b = &c->b;
   LLVMValueRef callee = LLVMGetCalledValue(inst);
   size_t len;
   const char *name = LLVMGetValueName2(callee, &len);
   const unsigned nargs = LLVMGetNumArgOperands(inst);
   if ((starts(name, "air.sincos.") || starts(name, "air.fast_sincos.")) && nargs == 2) {
      /* T sincos(T x, thread T *cosval): sin returned, cos stored through pointer */
      nir_def *x = call_getd(c, LLVMGetOperand(inst, 0));
      struct mf_air_pointer *cp = call_get(c, LLVMGetOperand(inst, 1));
      if (c->failed)
         return;
      if (!cp || (!is_mem_ptr(cp) && cp->kind != AV_NULL_PTR)) {
         call_fail(c, "sincos with an unsupported cosine pointer");
         return;
      }
      nir_def *sine = nir_fsin(b, x), *cosine = nir_fcos(b, x);
      if (c->opencl && starts(name, "air.sincos.")) {
         sine = mf_air_precise_math(b, "sin", &x, 1);
         cosine = mf_air_precise_math(b, "cos", &x, 1);
      }
      if (cp->kind != AV_NULL_PTR)
         call_store(c, c->destination, cosine);
      c->result = sine;
      return;
   }
   if ((starts(name, "air.modf.") || starts(name, "air.fast_modf.")) && nargs == 2) {
      /* T modf(T x, thread T *intpart): trunc stored through pointer, x - trunc returned */
      nir_def *x = call_getd(c, LLVMGetOperand(inst, 0));
      struct mf_air_pointer *ip = call_get(c, LLVMGetOperand(inst, 1));
      if (c->failed)
         return;
      if (!ip || (!is_mem_ptr(ip) && ip->kind != AV_NULL_PTR)) {
         call_fail(c, "modf with an unsupported integer-part pointer");
         return;
      }
      nir_def *tr = nir_ftrunc(b, x);
      if (ip->kind != AV_NULL_PTR)
         call_store(c, c->destination, tr);
      c->result = nir_fsub(b, x, tr);
      return;
   }
   if (starts(name, "air.lgamma_r.") || starts(name, "air.remquo.")) {
      /* the second result goes through the last argument */
      nir_def *x = call_getd(c, LLVMGetOperand(inst, 0)), *y = nargs == 3 ? call_getd(c, LLVMGetOperand(inst, 1)) : NULL;
      struct mf_air_pointer *out = call_get(c, LLVMGetOperand(inst, nargs - 1));
      if (c->failed)
         return;
      if (!is_mem_ptr(out)) {
         call_fail(c, "%s with an unsupported pointer", name);
         return;
      }
      nir_def *second, *r;
      if (y) {
         r = mf_air_remainder(b, x, y, &second);
      } else {
         r = mf_air_math(b, "lgamma", &x, 1, false);
         second = mf_air_gamma_sign(b, x);
      }
      call_store(c, c->destination, second);
      c->result = r;
      return;
   }
   nir_def *a[4] = { 0 };
   for (unsigned i = 0; i < nargs && i < 4; i++)
      a[i] = call_getd(c, LLVMGetOperand(inst, i));
   if (c->failed)
      return;
   nir_def *d = NULL;
   if (c->opencl) {
      char op[32];
      const char *type = strchr(name + 4, '.');
      snprintf(op, sizeof(op), "%.*s", type ? (int)(type - name - 4) : 0, name + 4);
      d = nargs ? mf_air_precise_math(b, op, a, nargs) : NULL;
      if (d) {
         c->result = d;
         return;
      }
   }
   /* Test before normalising the intrinsic name. Regular air.sqrt and
    * vector roots retain the existing lowering. */
   const bool compared_fast_root = !strcmp(name, "air.fast_sqrt.f32") && mf_air_sqrt_feeds_compare(inst);
   char nbuf[96];
   if (starts(name, "air.fast_") || starts(name, "air.half_")) {
      snprintf(nbuf, sizeof(nbuf), "air.%s", name + 9);
      name = nbuf;
   } else if (starts(name, "air.native_")) {
      snprintf(nbuf, sizeof(nbuf), "air.%s", name + 11);
      name = nbuf;
   }
   struct mf_air_simd_result simd = mf_air_simd_call(b, inst, name, a, nargs, t_int64, c->simd32 ? &c->tile : NULL,
                                                      c->blocks, simd_same_block);
   c->has_subgroups |= simd.has_subgroups;
   switch (simd.status) {
   case MF_SIMD_OTHER:
      break;
   case MF_SIMD_HANDLED:
      if (simd.value)
         c->result = simd.value;
      return;
   case MF_SIMD_MISSING:
      /* A zero-argument vote previously looked up the callee as operand zero. */
      call_getd(c, LLVMGetOperand(inst, 0));
      return;
   case MF_SIMD_SCRATCH:
      call_fail(c, "too many 32-wide SIMD-group operations (threadgroup memory for their lanes)");
      return;
   case MF_SIMD_DIVERGENT:
      call_fail(c, "%s in control flow that not every thread of the threadgroup takes: 32-wide SIMD-groups "
           "(a tile function's) are emulated with threadgroup barriers", LLVMGetValueName2(callee, &len));
      return;
   case MF_SIMD_BARRIER:
      call_fail(c, "simdgroup_barrier in control flow that not every thread of the threadgroup takes "
           "(32-wide SIMD-groups of a tile function)");
      return;
   case MF_SIMD_UNSUPPORTED:
      call_fail(c, "%s with 32-wide SIMD-groups (a tile function's) is not supported", name);
      return;
   }
   if (!strcmp(name, "air.discard_fragment")) {
      nir_demote(b);
      return;
   }
   uint32_t mask = 0;
   if (starts(name, "llvm.is.fpclass.") && nargs >= 2) {
      LLVMValueRef mv = LLVMGetOperand(inst, 1);
      if (LLVMIsAConstantInt(mv))
         mask = (uint32_t)LLVMConstIntGetZExtValue(mv);
   }
   LLVMTypeRef result = LLVMTypeOf(inst);
   unsigned width, bits;
   bool is_float;
   if (!type_shape(result, &width, &bits, &is_float))
      bits = 32;
   d = mf_air_intrinsic(b, name, a, nargs, bits, width, mask, compared_fast_root, c->opencl);
   if (d)
      c->result = d;
   else if (starts(name, "air.reverse_bits.") && a[0])
      call_fail(c, "air.reverse_bits unsupported bit size %u", a[0]->bit_size);
   else if (starts(name, "air."))
      call_fail(c, "AIR intrinsic %s not supported yet", name);
   else
      call_fail(c, "call to non-inlined function %.60s", name);
}
