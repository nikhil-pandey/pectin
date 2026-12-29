/* Internal NIR builders shared by air2nir.c and the compiler tests. */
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

void mf_air_unroll(nir_shader *shader);
bool mf_air_lower_int64(nir_shader *shader);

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
nir_def *mf_air_convert(nir_builder *b, nir_def *x, char from, char to, uint32_t bits);

/* Scalar or fixed vector constant, using the lowered AIR shape. */
nir_def *mf_air_numeric_constant(nir_builder *b, LLVMValueRef value, uint32_t width, uint32_t bits);

/* Plain LLVM instructions. The bitcast checks both the original LLVM
 * sizes and the possibly narrowed NIR shapes before repacking lanes. */
nir_def *mf_air_binary(nir_builder *b, LLVMOpcode op, nir_def *x, nir_def *y);
nir_def *mf_air_unary(nir_builder *b, LLVMOpcode op, nir_def *x, uint32_t bits);
nir_def *mf_air_bitcast(nir_builder *b, nir_def *x, uint32_t width, uint32_t bits,
                        uint32_t source_size, uint32_t dest_size);
/* A NULL element extracts the lane. A NULL index uses the immediate lane.
 * The shuffle mask contains count signed indices with LLVM's undef marker. */
nir_def *mf_air_element(nir_builder *b, nir_def *vector, nir_def *element, nir_def *index, uint32_t lane);
nir_def *mf_air_shuffle(nir_builder *b, nir_def *x, nir_def *y, const int32_t *mask, uint32_t count, int32_t undef);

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

/* Compare and store return a static diagnostic on failure, NULL on success.
 * Compare and select write the output only on success. */
const char *mf_air_compare_pointer(nir_builder *b, uint32_t pred, struct mf_air_address x,
                                   struct mf_air_address y, nir_def **out);
bool mf_air_select_pointer(nir_builder *b, nir_def *cond, struct mf_air_address x, struct mf_air_address y,
                           struct mf_air_address *out);
#ifdef PECTIN_AIR_POINTER_TEST
const char *mf_air_store_pointer_phi(nir_builder *b, struct mf_air_pointer root, struct mf_air_address incoming,
                                     nir_variable *offset, nir_variable *which, nir_variable *nn);
#endif

/* Borrow the initialized inline sampler table and count exclusively.
 * Return the table index, or UINT32_MAX if no slot is available. */
uint32_t mf_air_inline_sampler_slot(uint64_t bits, uint64_t (*slots)[8], uint32_t *count);

/* Memory operands belong to this shader. A private address names a
 * function-local uint array. A non-NULL byte displacement selects OpenCL
 * vector accesses in pieces of at most four lanes. Ordinary accesses use
 * the supplied power-of-two alignment, or four bytes for zero.
 * LLVM stores and OpenCL vector operations split 64-bit elements into
 * word pairs. Stores of a builtin's second result keep the native width.
 * Stores and transfers set writes_addresses on a global write and return
 * a static diagnostic on failure. A non-NULL byte selects memset. */
nir_def *mf_air_load(nir_builder *b, struct mf_air_address src, uint32_t n, uint32_t bits,
                      uint32_t align, nir_def *bytes);
const char *mf_air_store(nir_builder *b, struct mf_air_address dst, nir_def *value,
                         uint32_t align, nir_def *bytes, bool split64, bool *writes_addresses);
const char *mf_air_transfer(nir_builder *b, struct mf_air_address dst, struct mf_air_address src,
                            nir_def *byte, bool moving, uint32_t len, uint32_t align, bool *writes_addresses);

/* Resolve only the operands used by the memory operation. Exactly one output is
 * non-null. False means the translator has already diagnosed the lookup failure. */
typedef bool (*mf_air_memory_lookup)(void *data, LLVMValueRef operand, struct mf_air_address *address, nir_def **value);
struct mf_air_memory_result {
   nir_def *value;
   const char *error;
   bool handled, writes_memory, writes_addresses;
};
_Static_assert(sizeof(struct mf_air_memory_result) == 24 && _Alignof(struct mf_air_memory_result) == 8 &&
               offsetof(struct mf_air_memory_result, error) == 8 && offsetof(struct mf_air_memory_result, handled) == 16 &&
               offsetof(struct mf_air_memory_result, writes_memory) == 17 &&
               offsetof(struct mf_air_memory_result, writes_addresses) == 18, "AIR memory result");
struct mf_air_memory_result mf_air_memory_call(nir_builder *b, LLVMValueRef inst, uint32_t nargs, bool returns_void,
                                              bool int64, void *data, mf_air_memory_lookup lookup);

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

typedef struct mf_air_texture_operand (*mf_air_texture_lookup)(void *data, LLVMValueRef value, bool plain);
/* False leaves other intrinsics untouched. On success, AV_AGG denotes a
 * sample plus status. An empty AV_VALUE is an image write. */
bool mf_air_texture_call(nir_builder *b, LLVMValueRef inst, uint32_t nargs, bool fragment, bool int64,
                         void *data, mf_air_texture_lookup lookup, struct mf_air_texture_result *out);

/* Work-item and channel queries. A recognized call with a missing dimension
 * still contributes any buffer mask bits from loading the grid vector. */
struct mf_air_opencl_result {
   nir_def *value;
   uint32_t buffer_mask;
   bool handled, invalid_texture;
};
_Static_assert(sizeof(struct mf_air_opencl_result) == 16 && _Alignof(struct mf_air_opencl_result) == 8 &&
               offsetof(struct mf_air_opencl_result, buffer_mask) == 8 &&
               offsetof(struct mf_air_opencl_result, handled) == 12 &&
               offsetof(struct mf_air_opencl_result, invalid_texture) == 13, "AIR OpenCL query result");

struct mf_air_opencl_result mf_air_opencl_query(nir_builder *b, LLVMValueRef inst, uint32_t nargs,
                                                void *data, mf_air_texture_lookup lookup);

/* The second input is NULL for a single-vector shuffle. The mask sets the result width.
 * Returns NULL if the two inputs have different element widths. */
nir_def *mf_air_opencl_shuffle(nir_builder *b, nir_def *first, nir_def *second, nir_def *mask);

/* Inspect the kernel's argument metadata before binding thread coordinates. */
bool mf_air_has_implicit_imageblock(LLVMValueRef arguments);

/* Initial explicit imageblock placement after all shared globals. */
struct mf_air_imageblock_allocation {
   uint32_t base, shared_size;
};
_Static_assert(sizeof(struct mf_air_imageblock_allocation) == 8 && _Alignof(struct mf_air_imageblock_allocation) == 4 &&
               offsetof(struct mf_air_imageblock_allocation, shared_size) == 4, "AIR imageblock allocation");
struct mf_air_imageblock_allocation mf_air_allocate_imageblock(uint32_t shared_size, uint32_t min_w,
                                                               uint32_t min_h, uint32_t pixel_bytes);

/* Imageblock argument metadata belongs to the translator. The optional
 * size and base definitions and all results belong to the current shader. */
struct mf_air_imageblock {
   nir_def *size, *base;
   const uint32_t *offsets, *targets;
   uint32_t members, pixel_bytes, texture_mask;
};
enum mf_air_imageblock_status {
   MF_IB_OTHER,
   MF_IB_VALUE,
   MF_IB_SHARED,
   MF_IB_NULL,
   MF_IB_STORE,
   MF_IB_NO_ARGUMENT,
   MF_IB_OPERANDS,
   MF_IB_VARIABLE,
   MF_IB_MEMBER,
   MF_IB_CONFLICT,
   MF_IB_COORD,
   MF_IB_INTEGER,
   MF_IB_SAMPLE,
   MF_IB_ARITY,
   MF_IB_PIXEL,
   MF_IB_TEXTURE,
   MF_IB_SLICE,
};
struct mf_air_imageblock_result {
   nir_def *value;
   uint32_t status, detail, slot, min_w, min_h;
};
_Static_assert(sizeof(struct mf_air_imageblock) == 48 && _Alignof(struct mf_air_imageblock) == 8 &&
               offsetof(struct mf_air_imageblock, base) == 8 && offsetof(struct mf_air_imageblock, offsets) == 16 &&
               offsetof(struct mf_air_imageblock, targets) == 24 && offsetof(struct mf_air_imageblock, members) == 32 &&
               offsetof(struct mf_air_imageblock, pixel_bytes) == 36 &&
               offsetof(struct mf_air_imageblock, texture_mask) == 40, "AIR imageblock metadata");
_Static_assert(sizeof(struct mf_air_imageblock_result) == 32 && _Alignof(struct mf_air_imageblock_result) == 8 &&
               offsetof(struct mf_air_imageblock_result, status) == 8 &&
               offsetof(struct mf_air_imageblock_result, detail) == 12 &&
               offsetof(struct mf_air_imageblock_result, slot) == 16 &&
               offsetof(struct mf_air_imageblock_result, min_w) == 20 &&
               offsetof(struct mf_air_imageblock_result, min_h) == 24, "AIR imageblock result");

struct mf_air_imageblock_result mf_air_imageblock_call(nir_builder *b, LLVMValueRef inst, uint32_t count, bool int64,
                                                       const struct mf_air_imageblock *block, void *data,
                                                       mf_air_texture_lookup lookup);

/* Emit the tile's local position and thread index once per shader. */
struct mf_air_tile_coordinates {
   nir_def *position, *index;
};
_Static_assert(sizeof(struct mf_air_tile_coordinates) == 16 && _Alignof(struct mf_air_tile_coordinates) == 8 &&
               offsetof(struct mf_air_tile_coordinates, index) == 8, "AIR tile coordinates");
/* Supply the zero-initialized cache only for tile shaders. Other argument
 * kinds return NULL and leave the builder and cache unchanged. */
nir_def *mf_air_thread_value(nir_builder *b, LLVMValueRef kind, struct mf_air_tile_coordinates *tile);
nir_def *mf_air_cast_sysval(nir_builder *b, nir_def *value, LLVMValueRef arg, bool int64);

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
_Static_assert(sizeof(struct mf_air_publication) == 16 && _Alignof(struct mf_air_publication) == 8 &&
               offsetof(struct mf_air_publication, offset) == 8 && offsetof(struct mf_air_publication, is_float) == 12,
               "AIR lane publication");
_Static_assert(sizeof(struct mf_air_tile_state) == 272 && _Alignof(struct mf_air_tile_state) == 8 &&
               offsetof(struct mf_air_tile_state, scratch) == 8 && offsetof(struct mf_air_tile_state, count) == 12 &&
               offsetof(struct mf_air_tile_state, published) == 16, "AIR tile state");
_Static_assert(sizeof(struct mf_air_simd_result) == 16 && _Alignof(struct mf_air_simd_result) == 8 &&
               offsetof(struct mf_air_simd_result, status) == 8 && offsetof(struct mf_air_simd_result, has_subgroups) == 12,
               "AIR SIMD result");

/* The block lookup borrows the translator's map synchronously. Pass NULL
 * for tile outside tile functions. args is the same array as mf_air_intrinsic. */
typedef bool (*mf_air_same_block)(void *blocks, LLVMBasicBlockRef block, nir_def *value);
struct mf_air_simd_result mf_air_simd_call(nir_builder *b, LLVMValueRef inst, const char *name, nir_def *const *args,
                                           uint32_t count, bool int64, struct mf_air_tile_state *tile,
                                           void *blocks, mf_air_same_block same_block);

/* The optional secondary result is stored during emission, before later
 * instructions in the same call. An empty normalized name uses the callee. */
typedef void (*mf_air_store_result)(void *data, LLVMValueRef dest, nir_def *value);
struct mf_air_arithmetic_result {
   nir_def *value;
   const char *error;
   uint32_t reverse_bits;
   bool has_subgroups, demote;
   char normalized[96];
};
_Static_assert(sizeof(struct mf_air_arithmetic_result) == 120 && _Alignof(struct mf_air_arithmetic_result) == 8 &&
               offsetof(struct mf_air_arithmetic_result, error) == 8 &&
               offsetof(struct mf_air_arithmetic_result, reverse_bits) == 16 &&
               offsetof(struct mf_air_arithmetic_result, has_subgroups) == 20 &&
               offsetof(struct mf_air_arithmetic_result, demote) == 21 &&
               offsetof(struct mf_air_arithmetic_result, normalized) == 22, "AIR arithmetic result");

struct mf_air_arithmetic_result mf_air_arithmetic_call(nir_builder *b, LLVMValueRef inst, uint32_t count,
                                                       bool opencl, bool int64, void *data,
                                                       mf_air_texture_lookup lookup, mf_air_store_result store,
                                                       struct mf_air_tile_state *tile, void *blocks,
                                                       mf_air_same_block same_block);

/* name is normalized by emit_call. args holds the first min(count, 4) operands.
 * Return NULL when no arithmetic intrinsic matches. */
nir_def *mf_air_intrinsic(nir_builder *b, const char *name, nir_def *const *args, uint32_t count,
                          uint32_t bits, uint32_t width, uint32_t fpclass_mask, bool compared_fast_root,
                          bool opencl);

#endif
