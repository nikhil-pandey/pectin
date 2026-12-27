/* Original pointer queries from graphics/compiler/air2nir.c at c5e66b8.
 * The fixture supplies only the pointer fields of aval and simulates get().
 * Both versions use the same LLVM module and separate Mesa hash tables. */
#include "util/bitscan.h"
#include "util/hash_table.h"
#include "util/ralloc.h"

#define MAX_CAND 32u

struct ctx {
   struct hash_table *vals;
   struct hash_table *seen;
   unsigned resolved;
};

static struct mf_air_pointer *
get(struct ctx *c, LLVMValueRef v)
{
   ++c->resolved;
   if (!LLVMIsAGlobalVariable(v) && !LLVMIsAConstantExpr(v))
      return NULL;
   struct mf_air_pointer *a = rzalloc(c->vals, struct mf_air_pointer);
   a->kind = AV_PTR_PRIV;
   a->priv = v;
   _mesa_hash_table_insert(c->vals, v, a);
   return a;
}

static bool
is_mem_ptr(const struct mf_air_pointer *a)
{
   return a && (a->kind == AV_PTR_UBO || a->kind == AV_PTR_SSBO || a->kind == AV_PTR_SHARED ||
                a->kind == AV_PTR_PRIV || a->kind == AV_PTR_GLOBAL);
}

static uint64_t
ptr_cand(const struct mf_air_pointer *a)
{
   return a->cand ? a->cand : a->kind == AV_PTR_SSBO && a->res < 64u ? 1ull << a->res : 0;
}

/* Which memory a pointer-typed phi/select points into: follows GEPs, casts,
 * selects and phis back to the argument / global / alloca they derive from.
 * 1 = found (kind/res/priv in 'out'), 0 = no constraint (cycle or null),
 * -1 = unsupported. */
static int
ptr_root(struct ctx *c, LLVMValueRef v, struct mf_air_pointer *out, struct hash_table *seen, unsigned depth)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   if (he) {
      struct mf_air_pointer *a = he->data;
      if (a->kind == AV_NULL_PTR)
         return 0;
      if (!is_mem_ptr(a) || a->cand)
         return -1;
      out->kind = a->kind;
      out->res = a->res;
      out->priv = a->priv;
      return 1;
   }
   if (_mesa_hash_table_search(seen, v) || depth > 256)
      return 0;
   _mesa_hash_table_insert(seen, v, v);
   if (LLVMIsAConstantPointerNull(v) || LLVMIsAUndefValue(v) || LLVMIsAPoisonValue(v))
      return 0; /* null adds no buffer; undef may be taken as the other incoming pointer */
   if (LLVMIsAArgument(v) || LLVMIsAGlobalVariable(v) || LLVMIsAConstantExpr(v)) {
      struct mf_air_pointer *a = get(c, v);
      if (!a)
         return -1;
      if (a->kind == AV_NULL_PTR)
         return 0;
      if (!is_mem_ptr(a) || a->cand)
         return -1;
      out->kind = a->kind;
      out->res = a->res;
      out->priv = a->priv;
      return 1;
   }
   if (!LLVMIsAInstruction(v))
      return -1;
   LLVMValueRef ops[64];
   unsigned nops = 0;
   switch (LLVMGetInstructionOpcode(v)) {
   case LLVMLoad:   /* a pointer in an argument buffer */
      out->kind = AV_PTR_GLOBAL;
      out->res = 0;
      out->priv = NULL;
      return 1;
   case LLVMGetElementPtr:
   case LLVMBitCast:
   case LLVMAddrSpaceCast:
      ops[nops++] = LLVMGetOperand(v, 0);
      break;
   case LLVMSelect:
      ops[nops++] = LLVMGetOperand(v, 1);
      ops[nops++] = LLVMGetOperand(v, 2);
      break;
   case LLVMPHI:
      for (unsigned i = 0, n = LLVMCountIncoming(v); i < n && nops < 64; i++)
         ops[nops++] = LLVMGetIncomingValue(v, i);
      break;
   default:
      return -1;
   }
   int found = 0;
   for (unsigned i = 0; i < nops; i++) {
      struct mf_air_pointer r;
      memset(&r, 0, sizeof(r));
      const int k = ptr_root(c, ops[i], &r, seen, depth + 1);
      if (k < 0)
         return -1;
      if (!k)
         continue;
      if (found && (r.kind != out->kind || r.res != out->res || r.priv != out->priv))
         return -1;
      out->kind = r.kind;
      out->res = r.res;
      out->priv = r.priv;
      found = 1;
   }
   return found;
}

static bool
ptr_root_of(struct ctx *c, LLVMValueRef v, struct mf_air_pointer *out)
{
   struct hash_table *seen = _mesa_pointer_hash_table_create(NULL);
   memset(out, 0, sizeof(*out));
   const int k = ptr_root(c, v, out, seen, 0);
   _mesa_hash_table_destroy(seen, NULL);
   return k > 0;
}

/* the buffers a pointer-typed phi can point into (bits), followed back like ptr_root; false if one of
 * them is not a buffer. */
static bool
ptr_cand_rec(struct ctx *c, LLVMValueRef v, uint64_t *mask, struct hash_table *seen, unsigned depth)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   const struct mf_air_pointer *a = he ? he->data : NULL;
   if (!a && (LLVMIsAConstantPointerNull(v) || LLVMIsAUndefValue(v) || LLVMIsAPoisonValue(v)))
      return true;
   if (!a && (LLVMIsAArgument(v) || LLVMIsAGlobalVariable(v) || LLVMIsAConstantExpr(v)) && !(a = get(c, v)))
      return false;
   if (a) {
      *mask |= ptr_cand(a);
      return a->kind == AV_NULL_PTR || ptr_cand(a);
   }
   if (_mesa_hash_table_search(seen, v))
      return true;
   if (depth > 256 || !LLVMIsAInstruction(v))
      return false;
   _mesa_hash_table_insert(seen, v, v);
   switch (LLVMGetInstructionOpcode(v)) {
   case LLVMGetElementPtr:
   case LLVMBitCast:
   case LLVMAddrSpaceCast:
      return ptr_cand_rec(c, LLVMGetOperand(v, 0), mask, seen, depth + 1);
   case LLVMSelect:
      return ptr_cand_rec(c, LLVMGetOperand(v, 1), mask, seen, depth + 1) &&
             ptr_cand_rec(c, LLVMGetOperand(v, 2), mask, seen, depth + 1);
   case LLVMPHI:
      for (unsigned i = 0, n = LLVMCountIncoming(v); i < n; i++)
         if (!ptr_cand_rec(c, LLVMGetIncomingValue(v, i), mask, seen, depth + 1))
            return false;
      return true;
   default:
      return false;
   }
}

static uint64_t
ptr_cand_of(struct ctx *c, LLVMValueRef v)
{
   struct hash_table *seen = _mesa_pointer_hash_table_create(NULL);
   uint64_t mask = 0;
   const bool ok = ptr_cand_rec(c, v, &mask, seen, 0);
   _mesa_hash_table_destroy(seen, NULL);
   return ok && util_bitcount64(mask) <= MAX_CAND ? mask : 0;
}

/* True when every pointer 'v' can be (through GEPs, casts, selects and phis) is
 * a null pointer: an argument bound as AV_NULL_PTR or a null constant. */
static bool
ptr_null_rec(struct ctx *c, LLVMValueRef v, struct hash_table *seen, unsigned depth)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   if (he)
      return ((struct mf_air_pointer *)he->data)->kind == AV_NULL_PTR;
   if (_mesa_hash_table_search(seen, v))
      return true; /* a cycle adds no other root */
   if (depth > 256)
      return false;
   _mesa_hash_table_insert(seen, v, v);
   if (LLVMIsAConstantPointerNull(v) || LLVMIsAUndefValue(v) || LLVMIsAPoisonValue(v))
      return true;
   if (!LLVMIsAInstruction(v))
      return false;
   switch (LLVMGetInstructionOpcode(v)) {
   case LLVMGetElementPtr:
   case LLVMBitCast:
   case LLVMAddrSpaceCast:
      return ptr_null_rec(c, LLVMGetOperand(v, 0), seen, depth + 1);
   case LLVMSelect:
      return ptr_null_rec(c, LLVMGetOperand(v, 1), seen, depth + 1) &&
             ptr_null_rec(c, LLVMGetOperand(v, 2), seen, depth + 1);
   case LLVMPHI:
      for (unsigned i = 0, n = LLVMCountIncoming(v); i < n; i++)
         if (!ptr_null_rec(c, LLVMGetIncomingValue(v, i), seen, depth + 1))
            return false;
      return true;
   default:
      return false;
   }
}

/* True when pointer 'v' may be null: some GEP / cast / select / phi path leads to
 * a null pointer (constant, absent argument) or to a pointer that may be null. */
static bool
ptr_may_null_rec(struct ctx *c, LLVMValueRef v, struct hash_table *seen, unsigned depth)
{
   struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
   if (he) {
      const struct mf_air_pointer *a = he->data;
      return a->kind == AV_NULL_PTR || (is_mem_ptr(a) && a->nn);
   }
   if (_mesa_hash_table_search(seen, v))
      return false;
   if (depth > 256)
      return true;
   _mesa_hash_table_insert(seen, v, v);
   if (LLVMIsAConstantPointerNull(v))
      return true;
   if (LLVMIsAUndefValue(v) || LLVMIsAPoisonValue(v))
      return false; /* undef may be taken as any pointer: the other incoming one */
   if (LLVMIsAArgument(v) || LLVMIsAGlobalVariable(v) || LLVMIsAConstantExpr(v)) {
      const struct mf_air_pointer *a = get(c, v);
      return a && a->kind == AV_NULL_PTR;
   }
   if (!LLVMIsAInstruction(v))
      return false;
   switch (LLVMGetInstructionOpcode(v)) {
   case LLVMGetElementPtr:
   case LLVMBitCast:
   case LLVMAddrSpaceCast:
      return ptr_may_null_rec(c, LLVMGetOperand(v, 0), seen, depth + 1);
   case LLVMSelect:
      return ptr_may_null_rec(c, LLVMGetOperand(v, 1), seen, depth + 1) ||
             ptr_may_null_rec(c, LLVMGetOperand(v, 2), seen, depth + 1);
   case LLVMPHI:
      for (unsigned i = 0, n = LLVMCountIncoming(v); i < n; i++)
         if (ptr_may_null_rec(c, LLVMGetIncomingValue(v, i), seen, depth + 1))
            return true;
      return false;
   default:
      return false;
   }
}

static bool
ptr_may_null(struct ctx *c, LLVMValueRef v)
{
   struct hash_table *seen = _mesa_pointer_hash_table_create(NULL);
   const bool r = ptr_may_null_rec(c, v, seen, 0);
   _mesa_hash_table_destroy(seen, NULL);
   return r;
}

static bool
ptr_root_all_null(struct ctx *c, LLVMValueRef v)
{
   struct hash_table *seen = _mesa_pointer_hash_table_create(NULL);
   const bool r = ptr_null_rec(c, v, seen, 0);
   _mesa_hash_table_destroy(seen, NULL);
   return r;
}
