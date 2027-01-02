/* Internal NIR builders shared by the Rust AIR translator and the compiler tests. */
#ifndef MF_AIR_LOWER_H
#define MF_AIR_LOWER_H

#include "air_analysis.h"
#include "compiler/nir/nir_builder.h"

/* LLVM predicates cross as unsigned integers. Keep the numbers in air2nir.rs
 * in sync with the LLVM-C ABI, including on the driver's LLVM version. */
_Static_assert(LLVMIntEQ == 32 && LLVMIntNE == 33 && LLVMIntUGT == 34 && LLVMIntUGE == 35 &&
               LLVMIntULT == 36 && LLVMIntULE == 37 && LLVMIntSGT == 38 && LLVMIntSGE == 39 &&
               LLVMIntSLT == 40 && LLVMIntSLE == 41, "LLVM integer predicates");
_Static_assert(LLVMRealPredicateFalse == 0 && LLVMRealOEQ == 1 && LLVMRealOGT == 2 && LLVMRealOGE == 3 &&
               LLVMRealOLT == 4 && LLVMRealOLE == 5 && LLVMRealONE == 6 && LLVMRealORD == 7 &&
               LLVMRealUNO == 8 && LLVMRealUEQ == 9 && LLVMRealUGT == 10 && LLVMRealUGE == 11 &&
               LLVMRealULT == 12 && LLVMRealULE == 13 && LLVMRealUNE == 14 && LLVMRealPredicateTrue == 15,
               "LLVM real predicates");

/* Pointer analysis identifies the buffer. Lowering also needs its live NIR
 * byte offset, optional non-null predicate and optional run-time buffer slot.
 * All definitions and phi variables belong to the builder's shader. */
struct mf_air_address {
   struct mf_air_pointer root;
   nir_def *offset, *nn, *which;
};
_Static_assert(sizeof(struct mf_air_address) == 56 && _Alignof(struct mf_air_address) == 8 &&
               offsetof(struct mf_air_address, root) == 0 && offsetof(struct mf_air_address, offset) == 32 &&
               offsetof(struct mf_air_address, nn) == 40 && offsetof(struct mf_air_address, which) == 48,
               "AIR address layout");

#ifdef PECTIN_AIR_POINTER_TEST
struct mf_air_texture_operand;
typedef struct {
   void *data;
   struct mf_air_texture_operand (*read)(void *, LLVMValueRef, bool);
} mf_air_texture_lookup;
_Static_assert(sizeof(mf_air_texture_lookup) == 16 && _Alignof(mf_air_texture_lookup) == 8 &&
               offsetof(mf_air_texture_lookup, data) == 0 && offsetof(mf_air_texture_lookup, read) == 8,
               "AIR comparison readers");

/* The texture translator resolves operands lazily. A plain lookup yields
 * a shader-owned definition. A resource lookup supplies its kind, slot and
 * optional texture predicate or AV_PTR_SHARED byte offset in def. It borrows the translator
 * only for this call and leaves the LLVM module unmodified. */
struct mf_air_texture_operand {
   nir_def *def;
   enum aval_kind kind;
   uint32_t slot;
};
struct mf_air_texture_result {
   nir_def *value;
   const char *error;
   enum aval_kind kind;
   uint32_t slot;
   uint8_t dimension;
   bool gradients;
};
_Static_assert(_Alignof(struct mf_air_texture_operand) == 8 && _Alignof(struct mf_air_texture_result) == 8,
               "AIR texture record alignment");
_Static_assert(sizeof(struct mf_air_texture_operand) == 16 && offsetof(struct mf_air_texture_operand, kind) == 8 &&
               offsetof(struct mf_air_texture_operand, slot) == 12, "AIR texture operand");
_Static_assert(sizeof(struct mf_air_texture_result) == 32 && offsetof(struct mf_air_texture_result, error) == 8 &&
               offsetof(struct mf_air_texture_result, kind) == 16 && offsetof(struct mf_air_texture_result, slot) == 20 &&
               offsetof(struct mf_air_texture_result, dimension) == 24 &&
               offsetof(struct mf_air_texture_result, gradients) == 25, "AIR texture result");

/* False leaves other intrinsics untouched. On success, AV_AGG denotes a
 * sample plus status. An empty AV_VALUE is an image write. */
bool mf_air_texture_call(nir_builder *b, LLVMValueRef inst, uint32_t nargs, bool fragment, bool int64,
                         mf_air_texture_lookup lookup, struct mf_air_texture_result *out);

#endif

/* Tile functions share published lane values across calls in one shader.
 * Start with a zeroed state and supply the uniform argument mask. */
struct mf_air_publication {
   nir_def *def;
   uint32_t offset;
   bool is_float;
};
struct mf_air_tile_state {
   uint64_t uniform_args;
   uint32_t scratch, count;
   struct mf_air_publication published[16];
};
_Static_assert(sizeof(struct mf_air_publication) == 16 && _Alignof(struct mf_air_publication) == 8 &&
               offsetof(struct mf_air_publication, offset) == 8 && offsetof(struct mf_air_publication, is_float) == 12,
               "AIR lane publication");
_Static_assert(sizeof(struct mf_air_tile_state) == 272 && _Alignof(struct mf_air_tile_state) == 8 &&
               offsetof(struct mf_air_tile_state, scratch) == 8 && offsetof(struct mf_air_tile_state, count) == 12 &&
               offsetof(struct mf_air_tile_state, published) == 16, "AIR tile state");

/* The block lookup borrows the translator's map synchronously. */
typedef bool (*mf_air_same_block)(void *blocks, LLVMBasicBlockRef block, nir_def *value);

#ifdef PECTIN_AIR_POINTER_TEST
enum mf_air_simd_status {
   MF_SIMD_OTHER,
   MF_SIMD_HANDLED,
   MF_SIMD_MISSING,
   MF_SIMD_SCRATCH,
   MF_SIMD_DIVERGENT,
   MF_SIMD_BARRIER,
   MF_SIMD_UNSUPPORTED,
};
struct mf_air_simd_result {
   nir_def *value;
   uint32_t status;
   bool has_subgroups;
};
_Static_assert(sizeof(struct mf_air_simd_result) == 16 && _Alignof(struct mf_air_simd_result) == 8 &&
               offsetof(struct mf_air_simd_result, status) == 8 && offsetof(struct mf_air_simd_result, has_subgroups) == 12,
               "AIR SIMD result");

/* Pass NULL for tile outside tile functions. args supplies up to four operands. */
struct mf_air_simd_result mf_air_simd_call(nir_builder *b, LLVMValueRef inst, const char *name, nir_def *const *args,
                                           uint32_t count, bool int64, struct mf_air_tile_state *tile,
                                           void *blocks, mf_air_same_block same_block);
#endif

#endif
