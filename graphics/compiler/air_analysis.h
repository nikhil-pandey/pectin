/* LLVM analysis and function-constant specialization during AIR translation. */
#ifndef MF_AIR_ANALYSIS_H
#define MF_AIR_ANALYSIS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <llvm-c/Core.h>

/* Check the stable LLVM-C discriminants used by llvm/ir.rs against the
 * specific LLVM linked into each slice of the driver. */
_Static_assert(sizeof(LLVMTypeKind) == 4 && LLVMHalfTypeKind == 1 && LLVMFloatTypeKind == 2 &&
               LLVMDoubleTypeKind == 3 && LLVMX86_FP80TypeKind == 4 && LLVMFP128TypeKind == 5 &&
               LLVMPPC_FP128TypeKind == 6 && LLVMIntegerTypeKind == 8 && LLVMStructTypeKind == 10 &&
               LLVMArrayTypeKind == 11 && LLVMPointerTypeKind == 12 && LLVMVectorTypeKind == 13 &&
               LLVMScalableVectorTypeKind == 17 && LLVMBFloatTypeKind == 18,
               "LLVM type kinds");
_Static_assert(sizeof(LLVMOpcode) == 4 && LLVMRet == 1 && LLVMSwitch == 3 && LLVMUnreachable == 7 &&
               LLVMUncondBr == 70 && LLVMCondBr == 71 &&
               LLVMAdd == 8 && LLVMFAdd == 9 && LLVMSub == 10 && LLVMFSub == 11 && LLVMMul == 12 &&
               LLVMFMul == 13 && LLVMUDiv == 14 && LLVMSDiv == 15 && LLVMFDiv == 16 && LLVMURem == 17 &&
               LLVMSRem == 18 && LLVMFRem == 19 && LLVMShl == 20 && LLVMLShr == 21 && LLVMAShr == 22 &&
               LLVMAnd == 23 && LLVMOr == 24 && LLVMXor == 25 && LLVMLoad == 27 && LLVMStore == 28 &&
               LLVMGetElementPtr == 29 && LLVMTrunc == 30 && LLVMZExt == 31 && LLVMSExt == 32 &&
               LLVMFPToUI == 33 && LLVMFPToSI == 34 && LLVMUIToFP == 35 && LLVMSIToFP == 36 &&
               LLVMFPTrunc == 37 && LLVMFPExt == 38 && LLVMBitCast == 41 && LLVMICmp == 42 && LLVMFCmp == 43 &&
               LLVMPHI == 44 && LLVMCall == 45 && LLVMSelect == 46 && LLVMExtractElement == 50 &&
               LLVMInsertElement == 51 && LLVMShuffleVector == 52 && LLVMExtractValue == 53 &&
               LLVMInsertValue == 54 && LLVMAddrSpaceCast == 60 && LLVMFNeg == 66 && LLVMFreeze == 68,
               "LLVM instruction opcodes");
_Static_assert(sizeof(LLVMLinkage) == 4 && LLVMExternalLinkage == 0 && LLVMLinkOnceODRLinkage == 3 &&
               LLVMWeakODRLinkage == 6 && LLVMInternalLinkage == 8 && LLVMPrivateLinkage == 9,
               "LLVM global linkage");

/* Specialization mutates the caller's module before globalopt. Only
 * initialized rows of the optional constants are read. On failure the name
 * and type borrow the module until the translator formats its diagnostic. */
struct mf_air_constants;
enum mf_air_specialization_status {
   MF_AIR_FC_DONE,
   MF_AIR_FC_LIMIT,
   MF_AIR_FC_MALFORMED,
   MF_AIR_FC_INDEX,
   MF_AIR_FC_UNSUPPORTED,
};
struct mf_air_specialization {
   uint32_t status;
   int64_t detail;
   LLVMValueRef name;
   LLVMTypeRef type;
};
_Static_assert(sizeof(struct mf_air_specialization) == 32 && _Alignof(struct mf_air_specialization) == 8 &&
               offsetof(struct mf_air_specialization, detail) == 8 &&
               offsetof(struct mf_air_specialization, name) == 16 &&
               offsetof(struct mf_air_specialization, type) == 24, "AIR specialization result");
struct mf_air_specialization mf_air_specialize(LLVMModuleRef module, const struct mf_air_constants *values,
                                               uint64_t declared[2]);
bool mf_air_static_init_evaluated(LLVMModuleRef module);
/* An active predicate removes two metadata entries from the writable array.
 * Return 1 for present, 0 for absent, or -1 if the predicate did not fold. */
int mf_air_fc_predicate(LLVMValueRef *ops, unsigned *count, unsigned at);

/* Interface metadata borrows the module until the input or output is emitted.
 * Binding fails on an unresolved predicate or a native emission error. */
struct mf_air_io_binding {
   LLVMValueRef kind, detail, members;
   int64_t address_space, target, clip_count;
   uint32_t index, location, size;
   bool present, uniform, unused, flat, linear, centroid, sample;
   bool second_source, any_depth, has_space, has_clip_count;
};
_Static_assert(sizeof(struct mf_air_io_binding) == 72 && _Alignof(struct mf_air_io_binding) == 8 &&
               offsetof(struct mf_air_io_binding, address_space) == 24 &&
               offsetof(struct mf_air_io_binding, index) == 48 &&
               offsetof(struct mf_air_io_binding, present) == 60 &&
               offsetof(struct mf_air_io_binding, has_clip_count) == 70, "AIR binding layout");
struct ctx;
struct outputs;
bool mf_air_bind_interface(struct ctx *ctx, LLVMValueRef fn, LLVMValueRef inputs,
                           LLVMTypeRef ret, LLVMValueRef outputs, struct outputs *vars);
struct mf_air_tile_error {
   int64_t target, offset;
   uint32_t index;
};
_Static_assert(sizeof(struct mf_air_tile_error) == 24 && offsetof(struct mf_air_tile_error, index) == 16,
               "AIR tile error");
bool mf_air_tile_members(LLVMValueRef members, uint32_t offsets[8], uint32_t targets[8], uint32_t *count,
                         uint32_t *mask, struct mf_air_tile_error *error);
bool mf_air_per_sample(LLVMValueRef args);

/* All handles borrow a live, immutable LLVM module for the call. The shape
 * query always writes the component count. For non-numeric types it leaves
 * the caller's bit width and floating-point flag untouched. */
bool mf_air_type_shape(LLVMTypeRef t, bool int64, unsigned *ncomp, unsigned *bits, bool *is_float);
unsigned mf_air_raw_bits(LLVMTypeRef t);
/* An integer attribute or the initializer left by a folded constructor. */
bool mf_air_integer_expression(LLVMValueRef value, int64_t *out);
bool mf_air_uses_int64(LLVMValueRef fn);
bool mf_air_stores_device_memory(LLVMValueRef fn);
bool mf_air_global_is_fixed_table(LLVMValueRef global);
bool mf_air_sqrt_feeds_compare(LLVMValueRef root);
/* A borrowed static string, or NULL for a plain address. */
const char *mf_air_opaque_use(LLVMValueRef pointer);

/* Block order visits reachable blocks once in reverse postorder. The callback
 * marks a block in a fresh set and returns true on its first visit. The output
 * has capacity slots. A zero result reports failure. */
typedef bool (*mf_air_visit_block)(void *seen, LLVMBasicBlockRef block);
unsigned mf_air_block_order(LLVMValueRef fn, LLVMBasicBlockRef *out, unsigned capacity,
                            void *seen, mf_air_visit_block visit);

/* For emulated 32-lane SIMD groups, all threads must reach a barrier equally
 * often. Bits in uniform_args denote threadgroup-uniform function arguments. */
bool mf_air_block_uniform(LLVMBasicBlockRef block, uint64_t uniform_args, bool *in_cycle);

enum aval_kind {
   AV_VALUE,
   AV_AGG,
   AV_PTR_UBO,
   AV_PTR_SSBO,
   AV_PTR_SHARED,
   AV_PTR_PRIV,      /* thread-private memory (alloca): words of a function_temp array */
   AV_PTR_GLOBAL,    /* a pointer read from an argument buffer: 'offset' is the GPU address (V3D's
                      * address space is 32 bits), 0 = null */
   AV_NULL_PTR,
   AV_TEXTURE,
   AV_SAMPLER,
};

/* Only the pointer fields of an aval cross the boundary. The shader owns
 * the private variable, which is compared by identity and never dereferenced. */
struct mf_air_pointer {
   enum aval_kind kind;
   unsigned res;
   void *priv;
   uint64_t cand;
   bool nn;
};

_Static_assert(sizeof(enum aval_kind) == 4 && AV_VALUE == 0 && AV_AGG == 1 &&
               AV_PTR_UBO == 2 && AV_PTR_SSBO == 3 &&
               AV_PTR_SHARED == 4 && AV_PTR_PRIV == 5 && AV_PTR_GLOBAL == 6 && AV_NULL_PTR == 7 &&
               AV_TEXTURE == 8 && AV_SAMPLER == 9,
               "AIR pointer kinds");
_Static_assert(sizeof(struct mf_air_pointer) == 32 && _Alignof(struct mf_air_pointer) == 8 &&
               offsetof(struct mf_air_pointer, kind) == 0 && offsetof(struct mf_air_pointer, res) == 4 &&
               offsetof(struct mf_air_pointer, priv) == 8 && offsetof(struct mf_air_pointer, cand) == 16 &&
               offsetof(struct mf_air_pointer, nn) == 24, "AIR pointer layout");
/* Each synchronous walk has a fresh seen set. Both callbacks borrow the
 * translator and leave LLVM untouched. Only a resolving lookup can call get(). */
typedef bool (*mf_air_pointer_lookup)(void *data, LLVMValueRef v, bool resolve, struct mf_air_pointer *out);
typedef bool (*mf_air_pointer_seen)(void *data, LLVMValueRef v, bool record);

#ifdef PECTIN_AIR_POINTER_TEST
/* The standalone LLVM comparison checks each walk independently. Root and
 * candidate queries write out on success. Null queries ignore out. */
enum mf_air_pointer_query {
   MF_AIR_ALL_NULL,
   MF_AIR_POINTER_ROOT,
   MF_AIR_CANDIDATES,
   MF_AIR_MAY_NULL,
};
_Static_assert(sizeof(enum mf_air_pointer_query) == 4 && MF_AIR_ALL_NULL == 0 && MF_AIR_POINTER_ROOT == 1 &&
               MF_AIR_CANDIDATES == 2 && MF_AIR_MAY_NULL == 3, "AIR pointer queries");
bool mf_air_query_pointer(LLVMValueRef v, enum mf_air_pointer_query query, void *data,
                          mf_air_pointer_lookup lookup, mf_air_pointer_seen seen, struct mf_air_pointer *out);
#endif

#endif
