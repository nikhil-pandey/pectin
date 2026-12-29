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

/* AIR interface plans in air2nir/interface.rs. Stage is the metadata
 * index from air2nir::stage. Start all accumulated state at zero. */
struct mf_air_interface {
   uint64_t uniform_args;
   uint32_t tg_mask, tile_mask, offsets[8], targets[8], members, stage;
   bool int64, opencl, vertex_stores, simd32, per_sample;
};

enum mf_air_input_op {
   AIR_IN_NULL, AIR_IN_UNDEF, AIR_IN_VERTEX, AIR_IN_UBO, AIR_IN_SSBO, AIR_IN_SHARED,
   AIR_IN_TEXTURE, AIR_IN_SAMPLER, AIR_IN_FLAT, AIR_IN_LINEAR, AIR_IN_SMOOTH,
   AIR_IN_SAMPLE_ID, AIR_IN_SAMPLE_MASK, AIR_IN_POSITION, AIR_IN_FETCH, AIR_IN_LAYER,
   AIR_IN_FRONT_FACE, AIR_IN_POINT_COORD, AIR_IN_VERTEX_ID, AIR_IN_INSTANCE_ID,
   AIR_IN_BASE_INSTANCE, AIR_IN_BASE_VERTEX, AIR_IN_IMAGEBLOCK, AIR_IN_TILE,
};

enum mf_air_output_op {
   AIR_OUT_ABSENT, AIR_OUT_CLIP, AIR_OUT_POSITION, AIR_OUT_POINT_SIZE, AIR_OUT_VARYING,
   AIR_OUT_COLOR, AIR_OUT_SECOND_SOURCE, AIR_OUT_DEPTH, AIR_OUT_STENCIL, AIR_OUT_SAMPLE_MASK,
   AIR_OUT_LAYER,
};

struct mf_air_io_plan {
   LLVMValueRef name;
   uint32_t location, size, components, bits;
   bool floating, center, centroid, sample;
};

enum mf_air_io_problem {
   AIR_BAD_PREDICATE, AIR_BAD_ARGUMENT, AIR_BAD_VERTEX, AIR_BAD_CL_BUFFERS, AIR_BAD_SHARED_STAGE,
   AIR_BAD_SHARED_INDEX, AIR_BAD_ADDRESS_SPACE, AIR_BAD_BUFFER_INDEX, AIR_BAD_TEXTURE_INDEX,
   AIR_BAD_SAMPLER_INDEX, AIR_BAD_FRAGMENT, AIR_BAD_INPUT_TARGET, AIR_BAD_TILE_MEMBER,
   AIR_BAD_EMPTY_TILE, AIR_BAD_IMAGEBLOCK, AIR_BAD_INPUT_KIND, AIR_BAD_OUTPUT, AIR_BAD_CLIP,
   AIR_BAD_OUTPUT_TARGET, AIR_BAD_DEPTH, AIR_BAD_OUTPUT_KIND, AIR_BAD_VARYINGS,
};

struct mf_air_io_error {
   enum mf_air_io_problem problem;
   uint32_t index;
   int64_t number, offset;
   LLVMValueRef name;
};

_Static_assert(sizeof(struct mf_air_interface) == 96 && _Alignof(struct mf_air_interface) == 8 &&
               offsetof(struct mf_air_interface, offsets) == 16 && offsetof(struct mf_air_interface, targets) == 48 &&
               offsetof(struct mf_air_interface, members) == 80 && offsetof(struct mf_air_interface, stage) == 84 &&
               offsetof(struct mf_air_interface, int64) == 88 && offsetof(struct mf_air_interface, per_sample) == 92,
               "AIR interface state");
_Static_assert(sizeof(enum mf_air_input_op) == 4 && AIR_IN_TILE == 23 &&
               sizeof(enum mf_air_output_op) == 4 && AIR_OUT_LAYER == 10 &&
               sizeof(enum mf_air_io_problem) == 4 && AIR_BAD_VARYINGS == 21, "AIR interface operations");
_Static_assert(sizeof(struct mf_air_io_plan) == 32 && _Alignof(struct mf_air_io_plan) == 8 &&
               offsetof(struct mf_air_io_plan, location) == 8 && offsetof(struct mf_air_io_plan, components) == 16 &&
               offsetof(struct mf_air_io_plan, floating) == 24 && offsetof(struct mf_air_io_plan, sample) == 27,
               "AIR interface plan");
_Static_assert(sizeof(struct mf_air_io_error) == 32 && _Alignof(struct mf_air_io_error) == 8 &&
               offsetof(struct mf_air_io_error, number) == 8 && offsetof(struct mf_air_io_error, name) == 24,
               "AIR interface error");

struct ctx;
struct outputs;
struct nir_builder;
struct mf_air_varyings;
bool mf_air_bind_interface(struct ctx *ctx, struct nir_builder *builder, LLVMValueRef fn, LLVMValueRef inputs,
                           LLVMTypeRef ret, LLVMValueRef outputs, struct outputs *vars, struct mf_air_interface *io,
                           struct mf_air_varyings *varyings, struct mf_air_io_error *error);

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
