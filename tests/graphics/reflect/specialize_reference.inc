/* Function-constant specialization from graphics/compiler/air2nir.c after
 * the metadata and LLVM builder checks. Only the context and error recorder
 * are fixture-specific. */
static const char *
md_str(LLVMValueRef v)
{
   unsigned len;
   if (!v || !LLVMIsAMDString(v))
      return NULL;
   return LLVMGetMDString(v, &len);
}

static unsigned
md_ops(LLVMValueRef node, LLVMValueRef *ops, unsigned max)
{
   const unsigned total = LLVMGetMDNodeNumOperands(node);
   const unsigned n = total > max ? max : total;
   LLVMValueRef stack[64];
   LLVMValueRef *tmp = total <= 64 ? stack : malloc(total * sizeof(*tmp));
   if (!tmp)
      return 0;
   LLVMGetMDNodeOperands(node, tmp);
   memcpy(ops, tmp, n * sizeof(*ops));
   if (tmp != stack)
      free(tmp);
   return n;
}

/* LLVM's signed and unsigned accessors require representable values.
 * For wider metadata keep the low word returned by release builds. */
static LLVMValueRef
md_int_word(LLVMValueRef v)
{
   if (!v || !LLVMIsAConstantInt(v))
      return NULL;
   LLVMTypeRef type = LLVMTypeOf(v);
   if (LLVMGetIntTypeWidth(type) > 64)
      return LLVMConstTrunc(v, LLVMInt64TypeInContext(LLVMGetTypeContext(type)));
   return v;
}

static int64_t
md_int(LLVMValueRef v, int64_t dflt)
{
   LLVMValueRef word = md_int_word(v);
   return word ? LLVMConstIntGetSExtValue(word) : dflt;
}

/* An integer attribute that is either a constant or a function-constant
 * expression: Metal puts e.g. [[color(expr)]] in a global
 * (@__metal_implicit_attr_int_expr_N) that the air.static_init constructor
 * stores; after specialisation globalopt leaves the value as its initializer.
 * Returns false when it is neither. */
static bool
md_int_expr(LLVMValueRef v, int64_t *out)
{
   if (v && LLVMIsAGlobalVariable(v))
      v = LLVMGetInitializer(v);
   LLVMValueRef word = md_int_word(v);
   if (!word)
      return false;
   *out = LLVMConstIntGetSExtValue(word);
   return true;
}

/* Metadata entries predicated on a function constant look like
 *   { [i,] "air.function_constant", !{ptr @pred, type, name}, kind, ... }
 * Returns 1 = present (the two predicate entries are removed from ops),
 * 0 = absent, -1 = predicate did not fold (failure recorded). 'at' is the
 * index of the "air.function_constant" string. */
static int
fc_predicate(struct fc_context *c, LLVMValueRef *ops, unsigned *n, unsigned at)
{
   const char *k = *n > at + 2 ? md_str(ops[at]) : NULL;
   if (!k || strcmp(k, "air.function_constant"))
      return 1;
   LLVMValueRef node = ops[at + 1], pops[4];
   LLVMValueRef pred = node && LLVMIsAMDNode(node) && md_ops(node, pops, 4) >= 1 ? pops[0] : NULL;
   LLVMValueRef pv = pred && LLVMIsAGlobalVariable(pred) ? md_int_word(LLVMGetInitializer(pred)) : NULL;
   if (!pv) {
      fc_fail(c, "function-constant predicate did not fold");
      return -1;
   }
   if (!LLVMConstIntGetZExtValue(pv))
      return 0;
   memmove(&ops[at], &ops[at + 2], (*n - at - 2) * sizeof(ops[0]));
   *n -= 2;
   return 1;
}

/* ---- function constants ------------------------------------------------------
 *
 * AIR encodes [[function_constant(i)]] as an externally_initialized constant
 * global "<name>.MTL_FC_INIT_<i>_<type>" listed in !air.function_constants
 * (global, type name, name, index, required). A static constructor
 * (section "air.static_init", in llvm.global_ctors) copies those into the
 * internal globals the shader code loads, and computes the implicit
 * predicates for [[function_constant(x)]] arguments through
 * air.normalize_function_constant_predicate. We give each FC_INIT global its
 * value as an initializer, replace the normalise calls with (x != 0), and let
 * LLVM's globalopt evaluate the constructor; the loads then fold to
 * constants and simplifycfg drops the dead branches. */

static float
half_to_float(uint16_t h)
{
   const uint32_t s = (uint32_t)(h >> 15) << 31, e = (h >> 10) & 31, m = h & 1023;
   uint32_t u;
   if (e == 0) {
      if (!m) {
         u = s;
      } else { /* subnormal */
         float f = (float)m / 16777216.0f; /* m * 2^-24 */
         return s ? -f : f;
      }
   } else if (e == 31) {
      u = s | 0x7f800000u | (m << 13);
   } else {
      u = s | ((e + 112) << 23) | (m << 13);
   }
   float f;
   memcpy(&f, &u, 4);
   return f;
}

/* Build a constant of AIR type 't' from little-endian bytes (scalars and
 * vectors of ints/half/float). NULL if the type is not handled. */
static LLVMValueRef
fc_const(LLVMTypeRef t, const uint8_t *raw)
{
   LLVMTypeKind k = LLVMGetTypeKind(t);
   if (k == LLVMVectorTypeKind || k == LLVMArrayTypeKind) {
      LLVMTypeRef et = LLVMGetElementType(t);
      const uint64_t n = k == LLVMVectorTypeKind ? LLVMGetVectorSize(t) : LLVMGetArrayLength2(t);
      unsigned esz;
      switch (LLVMGetTypeKind(et)) {
      case LLVMIntegerTypeKind: esz = (LLVMGetIntTypeWidth(et) + 7) / 8; break;
      case LLVMHalfTypeKind: esz = 2; break;
      case LLVMFloatTypeKind: esz = 4; break;
      default: return NULL;
      }
      const unsigned stride = esz;
      if (n > 16 || n * stride > MF_AIR_FC_BYTES)
         return NULL;
      LLVMValueRef el[16];
      for (unsigned i = 0; i < n; i++)
         if (!(el[i] = fc_const(et, raw + i * stride)))
            return NULL;
      return k == LLVMVectorTypeKind ? LLVMConstVector(el, n) : LLVMConstArray2(et, el, n);
   }
   switch (k) {
   case LLVMIntegerTypeKind: {
      const unsigned w = LLVMGetIntTypeWidth(t);
      uint64_t v = 0;
      for (unsigned i = 0; i < (w + 7) / 8 && i < 8; i++)
         v |= (uint64_t)raw[i] << (8 * i);
      if (w == 1)
         v &= 1;
      return LLVMConstInt(t, v, 0);
   }
   case LLVMHalfTypeKind:
      return LLVMConstReal(t, half_to_float((uint16_t)(raw[0] | raw[1] << 8)));
   case LLVMFloatTypeKind: {
      float f;
      memcpy(&f, raw, 4);
      return LLVMConstReal(t, f);
   }
   default:
      return NULL;
   }
}

/* A call can refer to the same value more than once, e.g. in an operand
 * bundle. Keep the original 64-use limit and erase each instruction once. */
static unsigned
fc_distinct_calls(LLVMValueRef *calls, unsigned count)
{
   unsigned n = 0;
   for (unsigned i = 0; i < count; i++) {
      unsigned j = 0;
      while (j < n && calls[j] != calls[i])
         j++;
      if (j == n)
         calls[n++] = calls[i];
   }
   return n;
}

/* LLVM scalar and vector casts require matching element counts. */
static bool
fc_cast_types(LLVMValueRef call, LLVMTypeKind *from, LLVMTypeKind *to)
{
   if (!LLVMGetNumArgOperands(call))
      return false;
   LLVMTypeRef src = LLVMTypeOf(LLVMGetOperand(call, 0)), dst = LLVMTypeOf(call);
   *from = LLVMGetTypeKind(src);
   *to = LLVMGetTypeKind(dst);
   if (*from == LLVMVectorTypeKind || *from == LLVMScalableVectorTypeKind) {
      if (*from != *to || LLVMGetVectorSize(src) != LLVMGetVectorSize(dst))
         return false;
      *from = LLVMGetTypeKind(LLVMGetElementType(src));
      *to = LLVMGetTypeKind(LLVMGetElementType(dst));
   }
   return true;
}

static unsigned
fc_float_width(LLVMTypeKind kind)
{
   switch (kind) {
   case LLVMHalfTypeKind:
   case LLVMBFloatTypeKind: return 16;
   case LLVMFloatTypeKind: return 32;
   case LLVMDoubleTypeKind: return 64;
   case LLVMX86_FP80TypeKind: return 80;
   case LLVMFP128TypeKind:
   case LLVMPPC_FP128TypeKind: return 128;
   default: return 0;
   }
}

static bool
specialize(struct fc_context *c, const struct mf_air_constants *fc)
{
   const char *md = "air.function_constants";
   unsigned n = LLVMGetNamedMetadataNumOperands(c->mod, md);
   LLVMValueRef nodes[MF_AIR_MAX_FUNCTION_CONSTANTS];
   if (n > MF_AIR_MAX_FUNCTION_CONSTANTS) {
      fc_fail(c, "%u function constants (max %u)", n, MF_AIR_MAX_FUNCTION_CONSTANTS);
      return false;
   }
   LLVMGetNamedMetadataOperands(c->mod, md, nodes);
   for (unsigned i = 0; i < n; i++) {
      LLVMValueRef ops[8];
      if (md_ops(nodes[i], ops, 8) < 4 || !LLVMIsAGlobalVariable(ops[0])) {
         fc_fail(c, "malformed !air.function_constants entry");
         return false;
      }
      const int64_t idx = md_int(ops[3], -1);
      if (idx < 0 || idx >= MF_AIR_MAX_FUNCTION_CONSTANTS) {
         fc_fail(c, "function constant index %lld out of range", (long long)idx);
         return false;
      }
      c->info->function_constants[idx / 64] |= 1ull << (idx % 64);
      const bool defined = mf_air_constant_is_set(fc, (unsigned)idx);
      static const uint8_t zero[MF_AIR_FC_BYTES];
      const uint8_t *raw = defined ? fc->value[idx] : zero;
      LLVMValueRef g = ops[0];
      LLVMTypeRef t = LLVMGlobalGetValueType(g);
      LLVMValueRef init = fc_const(t, raw);
      if (!init) {
         const char *nm = md_str(ops[2]);
         char *ts = LLVMPrintTypeToString(t);
         fc_fail(c, "function constant %s of type %.40s not supported yet", nm ? nm : "?", ts);
         LLVMDisposeMessage(ts);
         return false;
      }
      LLVMSetInitializer(g, init);
      LLVMSetExternallyInitialized(g, 0);
      LLVMSetGlobalConstant(g, 1);

      /* air.is_function_constant_defined(ptr @g) -> constant */
      LLVMValueRef calls[64];
      unsigned nc = 0;
      for (LLVMUseRef u = LLVMGetFirstUse(g); u && nc < 64; u = LLVMGetNextUse(u)) {
         LLVMValueRef user = LLVMGetUser(u);
         if (!LLVMIsACallInst(user))
            continue;
         LLVMValueRef callee = LLVMGetCalledValue(user);
         size_t cl;
         const char *cn = callee ? LLVMGetValueName2(callee, &cl) : "";
         if (!strcmp(cn, "air.is_function_constant_defined"))
            calls[nc++] = user;
      }
      nc = fc_distinct_calls(calls, nc);
      for (unsigned k = 0; k < nc; k++) {
         if (LLVMGetTypeKind(LLVMTypeOf(calls[k])) != LLVMIntegerTypeKind)
            continue;
         LLVMReplaceAllUsesWith(calls[k], LLVMConstInt(LLVMTypeOf(calls[k]), defined, 0));
         LLVMInstructionEraseFromParent(calls[k]);
      }
   }

   /* air.normalize_function_constant_predicate.iN(x) -> zext(x != 0) */
   LLVMBuilderRef bld = LLVMCreateBuilderInContext(LLVMGetModuleContext(c->mod));
   for (LLVMValueRef f = LLVMGetFirstFunction(c->mod); f; f = LLVMGetNextFunction(f)) {
      size_t len;
      const char *fname = LLVMGetValueName2(f, &len);
      if (strncmp(fname, "air.normalize_function_constant_predicate", 41))
         continue;
      LLVMValueRef calls[64];
      unsigned nc = 0;
      for (LLVMUseRef u = LLVMGetFirstUse(f); u && nc < 64; u = LLVMGetNextUse(u)) {
         LLVMValueRef user = LLVMGetUser(u);
         if (LLVMIsACallInst(user))
            calls[nc++] = user;
      }
      nc = fc_distinct_calls(calls, nc);
      for (unsigned i = 0; i < nc; i++) {
         LLVMTypeKind from, to;
         if (!fc_cast_types(calls[i], &from, &to) || to != LLVMIntegerTypeKind ||
             (from != LLVMIntegerTypeKind && from != LLVMPointerTypeKind))
            continue;
         LLVMPositionBuilderBefore(bld, calls[i]);
         LLVMValueRef x = LLVMGetOperand(calls[i], 0);
         LLVMValueRef ne = LLVMBuildICmp(bld, LLVMIntNE, x, LLVMConstNull(LLVMTypeOf(x)), "");
         LLVMValueRef z = LLVMBuildZExt(bld, ne, LLVMTypeOf(calls[i]), "");
         LLVMReplaceAllUsesWith(calls[i], z);
         LLVMInstructionEraseFromParent(calls[i]);
      }
   }
   /* air.convert.<dk>.<dtype>.<sk>.<stype> in the constructor -> an LLVM cast, which globalopt folds */
   for (LLVMValueRef f = LLVMGetFirstFunction(c->mod); f; f = LLVMGetNextFunction(f)) {
      const char *sec = LLVMGetSection(f);
      if (!sec || strcmp(sec, "air.static_init"))
         continue;
      for (LLVMBasicBlockRef bb = LLVMGetFirstBasicBlock(f); bb; bb = LLVMGetNextBasicBlock(bb)) {
         for (LLVMValueRef i = LLVMGetFirstInstruction(bb), next; i; i = next) {
            next = LLVMGetNextInstruction(i);
            LLVMValueRef callee = LLVMIsACallInst(i) ? LLVMGetCalledValue(i) : NULL;
            size_t len;
            const char *cn = callee ? LLVMGetValueName2(callee, &len) : "";
            if (strncmp(cn, "air.convert.", 12) || strlen(cn) <= 16)
               continue;
            const char dk = cn[12], *q = strchr(cn + 14, '.'), sk = q ? q[1] : 0;
            LLVMTypeKind from, to;
            if (!fc_cast_types(i, &from, &to) ||
                (sk == 'f' ? !fc_float_width(from) : from != LLVMIntegerTypeKind) ||
                (dk == 'f' ? !fc_float_width(to) : to != LLVMIntegerTypeKind))
               continue;
            /* FPExt and FPTrunc require a strict width change. LLVM
             * eliminates identity casts, but not half <-> bfloat. */
            if (sk == 'f' && dk == 'f' && from != to && fc_float_width(from) == fc_float_width(to))
               continue;
            LLVMValueRef x = LLVMGetOperand(i, 0), y;
            LLVMTypeRef t = LLVMTypeOf(i);
            LLVMPositionBuilderBefore(bld, i);
            if (dk == 'f')
               y = sk == 'f' ? LLVMBuildFPCast(bld, x, t, "") : sk == 's' ? LLVMBuildSIToFP(bld, x, t, "")
                 : sk == 'u' ? LLVMBuildUIToFP(bld, x, t, "") : NULL;
            else if (dk == 's' || dk == 'u')
               y = sk != 'f' ? (sk == 's' || sk == 'u' ? LLVMBuildIntCast2(bld, x, t, sk == 's', "") : NULL)
                 : dk == 's' ? LLVMBuildFPToSI(bld, x, t, "") : LLVMBuildFPToUI(bld, x, t, "");
            else
               y = NULL;
            /* An identity cast returns its operand. In unreachable code
             * a call can itself be that operand. */
            if (!y || y == i)
               continue;
            LLVMReplaceAllUsesWith(i, y);
            LLVMInstructionEraseFromParent(i);
         }
      }
   }
   LLVMDisposeBuilder(bld);
   return true;
}

/* After globalopt the static constructor must be gone, or the loads of
 * function-constant globals would silently read their zero initializers. */
static bool
static_init_evaluated(struct fc_context *c)
{
   for (LLVMValueRef f = LLVMGetFirstFunction(c->mod); f; f = LLVMGetNextFunction(f)) {
      const char *sec = LLVMGetSection(f);
      if (sec && !strcmp(sec, "air.static_init") && LLVMCountBasicBlocks(f) > 0 &&
          LLVMGetFirstUse(f))
         return false;
   }
   return true;
}
