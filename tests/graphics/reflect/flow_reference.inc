/* Original control-flow queries from graphics/compiler/air2nir.c at
 * 2c3d612. Only the uniform argument mask is needed from the translator. */
struct uniform_context {
   uint64_t s32_uniform_args;
};

static unsigned
s32_bb_index(LLVMBasicBlockRef *bbs, unsigned n, LLVMBasicBlockRef bb)
{
   for (unsigned i = 0; i < n; i++)
      if (bbs[i] == bb)
         return i;
   return n;
}

/* blocks reachable from 'from' (not through 'avoid'); 'from' itself only via a cycle */
static void
s32_reach(LLVMBasicBlockRef *bbs, unsigned n, unsigned from, unsigned avoid, bool *seen)
{
   unsigned stack[256], sp = 0;
   memset(seen, 0, n * sizeof(bool));
   LLVMValueRef t = LLVMGetBasicBlockTerminator(bbs[from]);
   for (unsigned s = 0; t && s < LLVMGetNumSuccessors(t) && sp < 256; s++)
      stack[sp++] = s32_bb_index(bbs, n, LLVMGetSuccessor(t, s));
   while (sp) {
      const unsigned i = stack[--sp];
      if (i >= n || i == avoid || seen[i])
         continue;
      seen[i] = true;
      LLVMValueRef ti = LLVMGetBasicBlockTerminator(bbs[i]);
      for (unsigned s = 0; ti && s < LLVMGetNumSuccessors(ti) && sp < 256; s++)
         stack[sp++] = s32_bb_index(bbs, n, LLVMGetSuccessor(ti, s));
   }
}

static bool s32_uniform(struct uniform_context *c, LLVMValueRef v, LLVMValueRef *stack, unsigned depth);

static bool
s32_branch_uniform(struct uniform_context *c, LLVMBasicBlockRef bb, LLVMValueRef *stack, unsigned depth)
{
   LLVMValueRef t = LLVMGetBasicBlockTerminator(bb);
   if (!t)
      return false;
   if (LLVMGetNumSuccessors(t) <= 1)
      return true;
   const LLVMOpcode op = LLVMGetInstructionOpcode(t);
   if (op == LLVMCondBr)
      return s32_uniform(c, LLVMGetCondition(t), stack, depth + 1);
   if (op == LLVMSwitch)
      return s32_uniform(c, LLVMGetOperand(t, 0), stack, depth + 1);
   return false;
}

/* the same value in every thread of the threadgroup (conservative; a cycle is assumed
 * uniform until something on it is not) */
static bool
s32_uniform(struct uniform_context *c, LLVMValueRef v, LLVMValueRef *stack, unsigned depth)
{
   if (!v || depth >= 64)
      return false;
   if (LLVMIsAConstant(v))
      return true;
   if (LLVMIsAArgument(v)) {
      LLVMValueRef fn = LLVMGetParamParent(v);
      for (unsigned i = 0; i < LLVMCountParams(fn) && i < 64; i++)
         if (LLVMGetParam(fn, i) == v)
            return (c->s32_uniform_args >> i) & 1u;
      return false;
   }
   if (!LLVMIsAInstruction(v))
      return false;
   for (unsigned i = 0; i < depth; i++)
      if (stack[i] == v)
         return true;
   stack[depth] = v;
   const LLVMOpcode op = LLVMGetInstructionOpcode(v);
   const unsigned nops = (unsigned)LLVMGetNumOperands(v);
   switch (op) {
   case LLVMPHI: {
      for (unsigned i = 0; i < LLVMCountIncoming(v); i++)
         if (!s32_uniform(c, LLVMGetIncomingValue(v, i), stack, depth + 1))
            return false;
      /* which value arrives depends on every branch on the way here */
      LLVMValueRef fn = LLVMGetBasicBlockParent(LLVMGetInstructionParent(v));
      LLVMBasicBlockRef bbs[256];
      const unsigned n = LLVMCountBasicBlocks(fn);
      if (n > 256)
         return false;
      LLVMGetBasicBlocks(fn, bbs);
      const unsigned pi = s32_bb_index(bbs, n, LLVMGetInstructionParent(v));
      bool seen[256];
      for (unsigned x = 0; x < n; x++) {
         s32_reach(bbs, n, x, n, seen);
         if (pi < n && seen[pi] && !s32_branch_uniform(c, bbs[x], stack, depth + 1))
            return false;
      }
      return true;
   }
   case LLVMLoad: {
      LLVMValueRef ptr = LLVMGetOperand(v, 0);
      return LLVMGetPointerAddressSpace(LLVMTypeOf(ptr)) == 2 && s32_uniform(c, ptr, stack, depth + 1);
   }
   case LLVMCall: {
      LLVMValueRef callee = LLVMGetCalledValue(v);
      size_t len = 0;
      const char *nm = callee ? LLVMGetValueName2(callee, &len) : NULL;
      return nm && starts(nm, "air.get_simdgroup_size.");
   }
   case LLVMAdd: case LLVMFAdd: case LLVMSub: case LLVMFSub: case LLVMMul: case LLVMFMul:
   case LLVMUDiv: case LLVMSDiv: case LLVMFDiv: case LLVMURem: case LLVMSRem: case LLVMFRem:
   case LLVMShl: case LLVMLShr: case LLVMAShr: case LLVMAnd: case LLVMOr: case LLVMXor:
   case LLVMFNeg: case LLVMTrunc: case LLVMZExt: case LLVMSExt: case LLVMFPToUI: case LLVMFPToSI:
   case LLVMUIToFP: case LLVMSIToFP: case LLVMFPTrunc: case LLVMFPExt: case LLVMBitCast:
   case LLVMICmp: case LLVMFCmp: case LLVMSelect: case LLVMGetElementPtr: case LLVMExtractElement:
   case LLVMInsertElement: case LLVMShuffleVector: case LLVMExtractValue: case LLVMInsertValue:
   case LLVMFreeze:
      for (unsigned i = 0; i < nops; i++)
         if (!s32_uniform(c, LLVMGetOperand(v, i), stack, depth + 1))
            return false;
      return true;
   default:
      return false;
   }
}

/* Every thread of the threadgroup runs block 'bb' (as often as the others): it is on every
 * path from the entry to a return, and any cycle through it is left on uniform conditions. */
static bool
s32_block_uniform(struct uniform_context *c, LLVMBasicBlockRef bb, bool *in_cycle)
{
   LLVMValueRef fn = LLVMGetBasicBlockParent(bb);
   LLVMBasicBlockRef bbs[256];
   const unsigned n = LLVMCountBasicBlocks(fn);
   *in_cycle = false;
   if (n > 256)
      return false;
   LLVMGetBasicBlocks(fn, bbs);
   const unsigned bi = s32_bb_index(bbs, n, bb);
   if (bi == 0)
      return true;
   bool seen[256], back[256];
   /* from the entry without passing 'bb': no return may be reachable */
   s32_reach(bbs, n, 0, bi, seen);
   seen[0] = true;
   for (unsigned x = 0; x < n; x++) {
      LLVMValueRef t = LLVMGetBasicBlockTerminator(bbs[x]);
      if (seen[x] && x != bi && (!t || LLVMGetNumSuccessors(t) == 0))
         return false;
   }
   s32_reach(bbs, n, bi, n, seen);
   if (!seen[bi])
      return true;
   *in_cycle = true;
   /* A branch consumes a depth slot before its condition is visited.
    * Empty slots must not look like ancestors during cycle detection. */
   LLVMValueRef stack[64] = {0};
   for (unsigned x = 0; x < n; x++) {
      if (!seen[x])
         continue;
      s32_reach(bbs, n, x, n, back);
      if (back[bi] && !s32_branch_uniform(c, bbs[x], stack, 0))
         return false;
   }
   return true;
}

static unsigned
llvm_rpo(LLVMValueRef fn, LLVMBasicBlockRef *out, unsigned max, void *mem_ctx)
{
   struct hash_table *seen = _mesa_pointer_hash_table_create(mem_ctx);
   struct frame { LLVMBasicBlockRef bb; unsigned next; } *stack =
      ralloc_array(mem_ctx, struct frame, max + 1);
   LLVMBasicBlockRef *post = ralloc_array(mem_ctx, LLVMBasicBlockRef, max);
   unsigned sp = 0, np = 0;
   LLVMBasicBlockRef entry = LLVMGetEntryBasicBlock(fn);
   _mesa_hash_table_insert(seen, entry, entry);
   stack[sp++] = (struct frame){ entry, 0 };
   while (sp) {
      struct frame *f = &stack[sp - 1];
      LLVMValueRef term = LLVMGetBasicBlockTerminator(f->bb);
      unsigned ns = term ? LLVMGetNumSuccessors(term) : 0;
      if (f->next < ns) {
         LLVMBasicBlockRef s = LLVMGetSuccessor(term, f->next++);
         if (!_mesa_hash_table_search(seen, s) && sp <= max) {
            _mesa_hash_table_insert(seen, s, s);
            stack[sp++] = (struct frame){ s, 0 };
         }
      } else {
         post[np++] = f->bb;
         sp--;
      }
   }
   for (unsigned i = 0; i < np; i++)
      out[i] = post[np - 1 - i];
   _mesa_hash_table_destroy(seen, NULL);
   return np;
}
