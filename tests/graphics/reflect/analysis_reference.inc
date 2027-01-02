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
starts(const char *s, const char *p)
{
   return !strncmp(s, p, strlen(p));
}
