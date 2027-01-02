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

#endif
