/* Original LLVM queries from graphics/compiler/air2nir.c at 1298950. */
static _Thread_local bool t_int64;

static bool
type_shape(LLVMTypeRef t, unsigned *ncomp, unsigned *bits, bool *is_float)
{
   *ncomp = 1;
   if (LLVMGetTypeKind(t) == LLVMVectorTypeKind) {
      *ncomp = LLVMGetVectorSize(t);
      t = LLVMGetElementType(t);
   }
   switch (LLVMGetTypeKind(t)) {
   case LLVMFloatTypeKind: *bits = 32; *is_float = true; return true;
   case LLVMHalfTypeKind:  *bits = 16; *is_float = true; return true;
   case LLVMIntegerTypeKind:
      *bits = LLVMGetIntTypeWidth(t);
      *is_float = false;
      /* most 64-bit integers are the index/offset arithmetic of 64-bit pointers
       * (sext/zext to i64 before getelementptr); V3D addresses are 32-bit,
       * so they are translated as 32-bit values */
      if (*bits == 64 && !t_int64)
         *bits = 32;
      return *bits == 1 || *bits == 8 || *bits == 16 || *bits == 32 || *bits == 64;
   default:
      return false;
   }
}

static bool
is_int64(LLVMTypeRef t)
{
   if (LLVMGetTypeKind(t) == LLVMVectorTypeKind)
      t = LLVMGetElementType(t);
   return LLVMGetTypeKind(t) == LLVMIntegerTypeKind && LLVMGetIntTypeWidth(t) == 64;
}

/* Whether 'fn' does anything to a 64-bit integer whose result depends on its upper half. Adding,
 * multiplying, masking and truncating do not: the low 32 bits of the result need no more than the
 * low 32 bits of the operands. (Comparisons alone are loop counters of 32-bit indices.) */
static bool
uses_int64(LLVMValueRef fn)
{
   for (LLVMBasicBlockRef bb = LLVMGetFirstBasicBlock(fn); bb; bb = LLVMGetNextBasicBlock(bb)) {
      for (LLVMValueRef i = LLVMGetFirstInstruction(bb); i; i = LLVMGetNextInstruction(i)) {
         const unsigned n = LLVMGetNumOperands(i);
         bool wide = is_int64(LLVMTypeOf(i));
         for (unsigned k = 0; k < n && !wide; k++)
            wide = is_int64(LLVMTypeOf(LLVMGetOperand(i, k)));
         if (!wide)
            continue;
         switch (LLVMGetInstructionOpcode(i)) {
         case LLVMLShr: case LLVMAShr: case LLVMUDiv: case LLVMSDiv: case LLVMURem: case LLVMSRem:
         case LLVMUIToFP: case LLVMSIToFP: case LLVMFPToUI: case LLVMFPToSI: case LLVMBitCast:
         case LLVMLoad: case LLVMStore:
            return true;
         case LLVMCall: {
            LLVMValueRef f = LLVMGetCalledValue(i);
            size_t l;
            const char *nm = f ? LLVMGetValueName2(f, &l) : "";
            /* (OpenCL's take an element number or count of 64 bits) */
            const bool index = (!strncmp(nm, "air.vload", 9) || !strncmp(nm, "air.vstore", 10) ||
                                !strncmp(nm, "air.async_wg_", 13)) && !strstr(nm, "i64");
            if (strncmp(nm, "llvm.lifetime.", 14) && strncmp(nm, "air.is_uniform.", 15) && !index)
               return true;
            break;
         }
         default:
            break;
         }
      }
   }
   return false;
}

/* bits of a scalar or vector type as LLVM stores it (0: not a plain value) */
static unsigned
raw_bits(LLVMTypeRef t)
{
   unsigned n = 1;
   if (LLVMGetTypeKind(t) == LLVMVectorTypeKind) {
      n = LLVMGetVectorSize(t);
      t = LLVMGetElementType(t);
   }
   switch (LLVMGetTypeKind(t)) {
   case LLVMHalfTypeKind:    return n * 16;
   case LLVMFloatTypeKind:   return n * 32;
   case LLVMIntegerTypeKind: return n * LLVMGetIntTypeWidth(t);
   default:                  return 0;
   }
}

/* The initialiser of 'g' is its value in every execution: a 'constant' global
 * with an initialiser that the linker or the loader cannot replace. */
static bool
global_is_fixed_table(LLVMValueRef g)
{
   if (!LLVMIsGlobalConstant(g) || !LLVMGetInitializer(g) || LLVMIsExternallyInitialized(g))
      return false;
   switch (LLVMGetLinkage(g)) {
   case LLVMInternalLinkage:
   case LLVMPrivateLinkage:
   case LLVMExternalLinkage:
   case LLVMLinkOnceODRLinkage:
   case LLVMWeakODRLinkage:
      return true;
   default:
      return false;
   }
}

/* A one-ulp low estimate can turn a tie into a strict win, including
 * comparisons of a distance plus a bias. Only pay for the correction on
 * scalar roots used directly in a comparison or through one add/subtract. */
static bool
sqrt_feeds_compare(LLVMValueRef root)
{
   for (LLVMUseRef u = LLVMGetFirstUse(root); u; u = LLVMGetNextUse(u)) {
      LLVMValueRef use = LLVMGetUser(u);
      if (LLVMIsAFCmpInst(use))
         return true;
      if (!LLVMIsABinaryOperator(use))
         continue;
      LLVMOpcode op = LLVMGetInstructionOpcode(use);
      if (op != LLVMFAdd && op != LLVMFSub)
         continue;
      for (LLVMUseRef v = LLVMGetFirstUse(use); v; v = LLVMGetNextUse(v))
         if (LLVMIsAFCmpInst(LLVMGetUser(v)))
            return true;
   }
   return false;
}

static bool
starts(const char *s, const char *p)
{
   return !strncmp(s, p, strlen(p));
}

/* What a pointer read from memory stands for when it is not an address: AIR passes textures and
 * samplers as pointers too, told apart only by the calls that take them. NULL: an address. */
static const char *
opaque_use(LLVMValueRef v, unsigned depth)
{
   for (LLVMUseRef u = LLVMGetFirstUse(v); u; u = LLVMGetNextUse(u)) {
      LLVMValueRef user = LLVMGetUser(u);
      if (!LLVMIsAInstruction(user))
         continue;
      const char *what = NULL;
      switch (LLVMGetInstructionOpcode(user)) {
      case LLVMCall: {
         size_t len;
         const char *name = LLVMGetValueName2(LLVMGetCalledValue(user), &len);
         if (starts(name, "air.") && (strstr(name, "texture") || strstr(name, "depth")))
            what = LLVMGetPointerAddressSpace(LLVMTypeOf(v)) == 2 ? "sampler" : "texture";
         break;
      }
      case LLVMPHI:
      case LLVMSelect:
      case LLVMBitCast:
      case LLVMFreeze:
         if (depth < 8)
            what = opaque_use(user, depth + 1);
         break;
      default:
         break;
      }
      if (what)
         return what;
   }
   return NULL;
}

/* Whether a vertex function stores to device memory. Its device buffers are then SSBOs, as a kernel's. */
static bool
stores_device_memory(LLVMValueRef fn)
{
   for (LLVMBasicBlockRef bb = LLVMGetFirstBasicBlock(fn); bb; bb = LLVMGetNextBasicBlock(bb))
      for (LLVMValueRef i = LLVMGetFirstInstruction(bb); i; i = LLVMGetNextInstruction(i)) {
         LLVMValueRef p = LLVMIsAStoreInst(i) ? LLVMGetOperand(i, 1)
                          : LLVMIsAMemSetInst(i) || LLVMIsAMemCpyInst(i) || LLVMIsAMemMoveInst(i) ? LLVMGetOperand(i, 0) : NULL;
         if (p && LLVMGetPointerAddressSpace(LLVMTypeOf(p)) == 1)
            return true;
      }
   return false;
}
