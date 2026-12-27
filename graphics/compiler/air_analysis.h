/* Read-only LLVM queries used during AIR translation. */
#ifndef MF_AIR_ANALYSIS_H
#define MF_AIR_ANALYSIS_H

#include <stdbool.h>
#include <llvm-c/Core.h>

/* Check the stable LLVM-C discriminants used by llvm/ir.rs against the
 * specific LLVM linked into each slice of the driver. */
_Static_assert(sizeof(LLVMTypeKind) == 4 && LLVMHalfTypeKind == 1 && LLVMFloatTypeKind == 2 &&
               LLVMIntegerTypeKind == 8 && LLVMPointerTypeKind == 12 && LLVMVectorTypeKind == 13,
               "LLVM type kinds");
_Static_assert(sizeof(LLVMOpcode) == 4 && LLVMFAdd == 9 && LLVMFSub == 11 && LLVMUDiv == 14 &&
               LLVMSDiv == 15 && LLVMURem == 17 && LLVMSRem == 18 && LLVMLShr == 21 && LLVMAShr == 22 &&
               LLVMLoad == 27 && LLVMStore == 28 && LLVMFPToUI == 33 && LLVMFPToSI == 34 &&
               LLVMUIToFP == 35 && LLVMSIToFP == 36 && LLVMBitCast == 41 && LLVMFCmp == 43 &&
               LLVMPHI == 44 && LLVMCall == 45 && LLVMSelect == 46 && LLVMFreeze == 68,
               "LLVM instruction opcodes");
_Static_assert(sizeof(LLVMLinkage) == 4 && LLVMExternalLinkage == 0 && LLVMLinkOnceODRLinkage == 3 &&
               LLVMWeakODRLinkage == 6 && LLVMInternalLinkage == 8 && LLVMPrivateLinkage == 9,
               "LLVM global linkage");

/* All handles borrow a live, immutable LLVM module for the call. The shape
 * query always writes the component count. For non-numeric types it leaves
 * the caller's bit width and floating-point flag untouched. */
bool mf_air_type_shape(LLVMTypeRef t, bool int64, unsigned *ncomp, unsigned *bits, bool *is_float);
unsigned mf_air_raw_bits(LLVMTypeRef t);
bool mf_air_uses_int64(LLVMValueRef fn);
bool mf_air_stores_device_memory(LLVMValueRef fn);
bool mf_air_global_is_fixed_table(LLVMValueRef global);
bool mf_air_sqrt_feeds_compare(LLVMValueRef root);
/* A borrowed static string, or NULL for a plain address. */
const char *mf_air_opaque_use(LLVMValueRef pointer);

#endif
