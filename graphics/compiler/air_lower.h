/* Internal NIR arithmetic builders shared by air2nir.c and the compiler tests. */
#ifndef MF_AIR_LOWER_H
#define MF_AIR_LOWER_H

#include <llvm-c/Core.h>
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

enum air_bit_kind {
   AIR_CTZ,
   AIR_CLZ,
   AIR_POPCOUNT,
};

nir_def *mf_air_shift_count(nir_builder *b, nir_def *n);
nir_def *mf_air_bit_op(nir_builder *b, nir_def *x, uint32_t kind);
nir_def *mf_air_hyperbolic(nir_builder *b, nir_def *v, char which);
nir_def *mf_air_pack(nir_builder *b, const char *name, nir_def *v);
nir_def *mf_air_fcmp(nir_builder *b, uint32_t predicate, nir_def *x, nir_def *y);
nir_def *mf_air_icmp(nir_builder *b, uint32_t predicate, nir_def *x, nir_def *y);

#endif
