/* Private interface for the Metal compute dispatch planner. */
#ifndef PECTIN_MFCS_DISPATCH_H
#define PECTIN_MFCS_DISPATCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

/* Accesses recorded on a compute variant while lowering the template. */
struct compute_fetches {
   uint32_t base, other;
};
_Static_assert(sizeof(struct compute_fetches) == 8 && _Alignof(struct compute_fetches) == 4 &&
               offsetof(struct compute_fetches, base) == 0 && offsetof(struct compute_fetches, other) == 4,
               "compute_fetches");

struct mf_device;
struct mf_compute_pipeline;
struct nir_shader;
struct pectin_pending_ops;
struct pectin_access;

/* The compiler lock protects the device and scratch slot throughout setup.
 * An explicit backend replaces the borrowed connection and retains its ops. */
struct mf_backend_ops;
struct mf_bo;
struct mf_iokit;
struct pectin_cs_backend {
   const struct mf_backend_ops *ops;
   void *backend;
   struct mf_device *device;
   struct mf_bo **scratch;
   uint32_t conn;
   bool supplied;
   bool *initialized, *ready;
   FILE **stream;
   struct mf_iokit **client;
   const struct mf_backend_ops *iokit;
};
_Static_assert(sizeof(struct pectin_cs_backend) == 80 && _Alignof(struct pectin_cs_backend) == 8 &&
               offsetof(struct pectin_cs_backend, ops) == 0 && offsetof(struct pectin_cs_backend, backend) == 8 &&
               offsetof(struct pectin_cs_backend, device) == 16 && offsetof(struct pectin_cs_backend, scratch) == 24 &&
               offsetof(struct pectin_cs_backend, conn) == 32 && offsetof(struct pectin_cs_backend, supplied) == 36 &&
               offsetof(struct pectin_cs_backend, initialized) == 40 && offsetof(struct pectin_cs_backend, ready) == 48 &&
               offsetof(struct pectin_cs_backend, stream) == 56 && offsetof(struct pectin_cs_backend, client) == 64 &&
               offsetof(struct pectin_cs_backend, iokit) == 72, "pectin_cs_backend");
bool pectin_cs_initialize(const struct pectin_cs_backend *, void (*log)(const char *, ...),
                          const struct pectin_pending_ops *);

enum {
   PECTIN_CS_QUERY, PECTIN_CS_FETCH, PECTIN_CS_SAMPLE, PECTIN_CS_BUFFER_READ, PECTIN_CS_BUFFER_WRITE,
   PECTIN_CS_IMAGE_STORE, PECTIN_CS_LOCAL, PECTIN_CS_SUBGROUP, PECTIN_CS_OTHER,
};

struct pectin_cs_usage {
   uint32_t buf_used_mask, buf_write_mask;
   uint32_t tex_read_mask, tex_write_mask, tex_query_mask, smp_mask;
   bool retile_ok, coarsen_ok, has_subgroup, has_barrier, bar_in_loop, bar_if_phi;
};

_Static_assert(sizeof(struct pectin_cs_usage) == 32 && _Alignof(struct pectin_cs_usage) == 4 &&
               offsetof(struct pectin_cs_usage, buf_used_mask) == 0 &&
               offsetof(struct pectin_cs_usage, buf_write_mask) == 4 &&
               offsetof(struct pectin_cs_usage, tex_read_mask) == 8 &&
               offsetof(struct pectin_cs_usage, tex_write_mask) == 12 &&
               offsetof(struct pectin_cs_usage, tex_query_mask) == 16 &&
               offsetof(struct pectin_cs_usage, smp_mask) == 20 &&
               offsetof(struct pectin_cs_usage, retile_ok) == 24 &&
               offsetof(struct pectin_cs_usage, coarsen_ok) == 25 &&
               offsetof(struct pectin_cs_usage, has_subgroup) == 26 &&
               offsetof(struct pectin_cs_usage, has_barrier) == 27 &&
               offsetof(struct pectin_cs_usage, bar_in_loop) == 28 &&
               offsetof(struct pectin_cs_usage, bar_if_phi) == 29, "pectin_cs_usage");

#ifdef PECTIN_COMPILER_COMPARISON
struct mfcs_properties;
struct mfcs_properties pectin_cs_properties(const struct pectin_cs_usage *, uint32_t pixel_bytes,
                                             size_t requested, size_t width, size_t height);
#endif
/* Only compilation can fail. Visit the bindings under g_lock before compiling. */
enum { CS_DRAIN, CS_WAIT_BUFFER, CS_WAIT_TEXTURE, CS_COMPILE_BOX };
#ifdef PECTIN_COMPILER_COMPARISON
struct pectin_cs_usage pectin_cs_usage(uint32_t shared_size, uint32_t buffers);
void pectin_cs_barriers(struct pectin_cs_usage *, bool found, bool in_loop, bool bad_jump);
void pectin_cs_track(struct pectin_cs_usage *, uint8_t access, bool fixed, uint32_t index,
                     uint32_t sampler, const char *name);
#endif

struct pectin_cs_size {
   uint32_t axis[3];
};

struct pectin_image_block {
   uint32_t width, height, min_width, min_height, pixel_bytes, base, tile;
};

enum { PECTIN_CS_READY, PECTIN_CS_TILE_SIZE, PECTIN_CS_DIMENSIONS, PECTIN_CS_LENGTH, PECTIN_CS_LIMIT };
struct pectin_cs_memory {
   uint32_t status, width, height, total, slot, length;
   uint16_t lengths[31];
};
struct pectin_cs_placement {
   uint32_t offsets[31], total;
};
_Static_assert(sizeof(struct pectin_image_block) == 28 && _Alignof(struct pectin_image_block) == 4 &&
               offsetof(struct pectin_image_block, width) == 0 && offsetof(struct pectin_image_block, height) == 4 &&
               offsetof(struct pectin_image_block, min_width) == 8 && offsetof(struct pectin_image_block, min_height) == 12 &&
               offsetof(struct pectin_image_block, pixel_bytes) == 16 && offsetof(struct pectin_image_block, base) == 20 &&
               offsetof(struct pectin_image_block, tile) == 24, "pectin_image_block");
_Static_assert(sizeof(struct pectin_cs_memory) == 88 && _Alignof(struct pectin_cs_memory) == 4 &&
               offsetof(struct pectin_cs_memory, status) == 0 && offsetof(struct pectin_cs_memory, width) == 4 &&
               offsetof(struct pectin_cs_memory, height) == 8 && offsetof(struct pectin_cs_memory, total) == 12 &&
               offsetof(struct pectin_cs_memory, slot) == 16 && offsetof(struct pectin_cs_memory, length) == 20 &&
               offsetof(struct pectin_cs_memory, lengths) == 24, "pectin_cs_memory");
_Static_assert(sizeof(struct pectin_cs_placement) == 128 && _Alignof(struct pectin_cs_placement) == 4 &&
               offsetof(struct pectin_cs_placement, offsets) == 0 && offsetof(struct pectin_cs_placement, total) == 124,
               "pectin_cs_placement");

/* A single synchronous driver owns the cloned shader throughout lowering. */
struct pectin_cs_variant {
   uint32_t local[3], whole[3];
   uint32_t base, pixel_bytes;
   uint16_t width, height;
   bool bounded, coarsened, flush, buffers;
};

enum {
   CS_PARTIAL, CS_IMAGE, CS_HOIST, CS_GUARD, CS_COARSEN, CS_WORKGROUP, CS_FLUSH, CS_PLACE,
};
struct pectin_cs_step {
   uint32_t image_end;
   uint16_t physical[3];
   uint8_t stage;
};

_Static_assert(sizeof(struct pectin_cs_variant) == 40 && _Alignof(struct pectin_cs_variant) == 4 &&
               offsetof(struct pectin_cs_variant, local) == 0 && offsetof(struct pectin_cs_variant, whole) == 12 &&
               offsetof(struct pectin_cs_variant, base) == 24 && offsetof(struct pectin_cs_variant, pixel_bytes) == 28 &&
               offsetof(struct pectin_cs_variant, width) == 32 && offsetof(struct pectin_cs_variant, height) == 34 &&
               offsetof(struct pectin_cs_variant, bounded) == 36 && offsetof(struct pectin_cs_variant, coarsened) == 37 &&
               offsetof(struct pectin_cs_variant, flush) == 38 && offsetof(struct pectin_cs_variant, buffers) == 39,
               "pectin_cs_variant");
_Static_assert(sizeof(struct pectin_cs_step) == 12 && _Alignof(struct pectin_cs_step) == 4 &&
               offsetof(struct pectin_cs_step, image_end) == 0 && offsetof(struct pectin_cs_step, physical) == 4 &&
               offsetof(struct pectin_cs_step, stage) == 10, "pectin_cs_step");

/* Apply each pass synchronously to the private clone. Optimization passes
 * report progress so Rust can repeat the full sequence until stable. */
enum {
   CS_LOWER_VARS_TO_SSA, CS_COPY_PROP, CS_REMOVE_PHIS, CS_CONSTANT_FOLDING, CS_DEAD_CF,
   CS_DCE, CS_CONVERT_TO_LCSSA, CS_DIVERGENCE_ANALYSIS, CS_REMOVE_DEAD_VARIABLES, CS_ALGEBRAIC,
};

/* All callbacks are synchronous. Only translation acquires the compiler
 * lock during creation. The scan reports a barrier in a loop. The live
 * kernel name is NUL-terminated. Keep the bitcode live through translation. */
enum {
   CS_PIPELINE_NO_BACKEND, CS_PIPELINE_DUMP, CS_PIPELINE_ALLOCATE, CS_PIPELINE_TRANSLATE,
   CS_PIPELINE_IS_KERNEL, CS_PIPELINE_WRONG_STAGE, CS_PIPELINE_RELEASE_SHADER, CS_PIPELINE_FREE,
   CS_PIPELINE_SCAN, CS_PIPELINE_PRINT_SHADER, CS_PIPELINE_LOG,
};
struct pectin_cs_analysis;
struct pectin_air_stage;
struct mfcs_pipeline;
struct mf_air_constants;
/* Supply either a packed AIR table or selected words or raw rows. */
struct pectin_cs_constants {
   const struct mf_air_constants *packed;
   const uint64_t *set;
   const void *values;
   bool raw;
};
_Static_assert(sizeof(struct pectin_cs_constants) == 32 && _Alignof(struct pectin_cs_constants) == 8 &&
               offsetof(struct pectin_cs_constants, packed) == 0 && offsetof(struct pectin_cs_constants, set) == 8 &&
               offsetof(struct pectin_cs_constants, values) == 16 && offsetof(struct pectin_cs_constants, raw) == 24,
               "compute constant inputs");
struct pectin_cs_source {
   const void *bitcode;
   size_t size;
   const char *name;
   struct pectin_cs_constants inputs;
};
_Static_assert(sizeof(struct pectin_cs_source) == 56 && _Alignof(struct pectin_cs_source) == 8 &&
               offsetof(struct pectin_cs_source, bitcode) == 0 && offsetof(struct pectin_cs_source, size) == 8 &&
               offsetof(struct pectin_cs_source, name) == 16 && offsetof(struct pectin_cs_source, inputs) == 24,
               "compute source");
struct pectin_cs_template {
   char *name;
   void *shader;
   const struct pectin_cs_usage *usage;
   uint32_t stage, instructions, buffers, samplers;
};
_Static_assert(sizeof(struct pectin_cs_template) == 40 && _Alignof(struct pectin_cs_template) == 8 &&
               offsetof(struct pectin_cs_template, name) == 0 && offsetof(struct pectin_cs_template, shader) == 8 &&
               offsetof(struct pectin_cs_template, usage) == 16 && offsetof(struct pectin_cs_template, stage) == 24 &&
               offsetof(struct pectin_cs_template, instructions) == 28 && offsetof(struct pectin_cs_template, buffers) == 32 &&
               offsetof(struct pectin_cs_template, samplers) == 36, "compute template");
struct pectin_cs_creation {
   FILE **stream;
   struct mfcs_pipeline *(*allocate)(void *);
   struct pectin_air_stage (*begin)(void *, const struct mf_air_constants *);
   void (*end)(void);
   struct pectin_cs_template (*fields)(struct mfcs_pipeline *);
   const struct pectin_cs_analysis *analysis;
   void (*print)(struct nir_shader *, FILE *);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_creation) == 64 && _Alignof(struct pectin_cs_creation) == 8 &&
               offsetof(struct pectin_cs_creation, stream) == 0 && offsetof(struct pectin_cs_creation, allocate) == 8 &&
               offsetof(struct pectin_cs_creation, begin) == 16 && offsetof(struct pectin_cs_creation, end) == 24 &&
               offsetof(struct pectin_cs_creation, fields) == 32 && offsetof(struct pectin_cs_creation, analysis) == 40 &&
               offsetof(struct pectin_cs_creation, print) == 48 && offsetof(struct pectin_cs_creation, log) == 56,
               "compute creation");
struct mfcs_pipeline *pectin_cs_create(bool ready, void *context, const struct pectin_cs_source *,
                                       char *error, size_t size, const struct pectin_cs_creation *);
#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_test_cs_create(bool ready, void *context, bool (*perform)(void *, uint8_t));
#endif

/* Rust walks the private list under the compiler lock, reading the
 * successor before releasing each node during teardown.
 * Lookups keep keys immutable. Teardown frees each record after advancing.
 * The allocator copies the immutable key. Rust links the variant before
 * lowering. Compile consumes the NIR clone on either outcome. */
#define PECTIN_CS_KEY_BYTES 560
enum {
   CS_CACHE_PREVIOUS_FAILURE, CS_CACHE_INSERT, CS_CACHE_LOWER, CS_CACHE_DISCARD,
   CS_CACHE_HAS_SHARED, CS_CACHE_PACK, CS_CACHE_COMPILE, CS_CACHE_DESTROY, CS_CACHE_FREE,
};
#ifdef PECTIN_COMPILER_COMPARISON
typedef const uint8_t *(*pectin_cs_next_variant)(void *, bool *compiled);
typedef bool (*pectin_cs_cache_step)(void *, uint8_t step, uint32_t argument);
#endif
struct variant;
struct variant_key;
struct pectin_cs_node {
   struct variant *next;
   const struct variant_key *key;
   struct mf_compute_pipeline *program;
   bool compiled;
};
_Static_assert(sizeof(struct pectin_cs_node) == 32 && _Alignof(struct pectin_cs_node) == 8 &&
               offsetof(struct pectin_cs_node, next) == 0 && offsetof(struct pectin_cs_node, key) == 8 &&
               offsetof(struct pectin_cs_node, program) == 16 && offsetof(struct pectin_cs_node, compiled) == 24,
               "compute cache node");
typedef struct pectin_cs_node (*pectin_cs_inspect)(struct variant *);
/* Begin one box at a time under the lock. The cursor may only read the
 * temporary key during this request. Current is its selected list node.
 * Output is a separate exclusive slot for the resolved node or NULL. */
struct pectin_cs_request {
   void *context;
   struct variant **current;
   struct variant **output;
   struct variant **head;
   uint32_t *count;
   const char *name;
   char *error;
   size_t capacity;
   const bool *failed;
   uint32_t exact, writes;
};
struct pectin_cs_entry {
   struct variant *entry;
   struct variant **next;
   bool *ok;
   const uint32_t *shared, *units, *instructions;
};
/* Describe lends the clone and its live shared_size field. Placement reads
 * it after the flush mailbox and before rewriting shared buffer accesses. */
struct pectin_cs_program {
   struct pectin_cs_variant variant;
   void *shader;
   const uint32_t *shared;
};
/* The backend takes the NIR root and borrows the other fields. Only the
 * two shader capture fixtures substitute a compiler. */
struct pectin_cs_target {
   struct mf_device *device;
   struct nir_shader *shader;
   struct mf_compute_pipeline *output;
   FILE *log;
   uint32_t mask;
   bool (*capture)(struct mf_device *, struct nir_shader *, uint32_t, struct mf_compute_pipeline *, FILE *);
};
_Static_assert(sizeof(struct pectin_cs_target) == 48 && _Alignof(struct pectin_cs_target) == 8 &&
               offsetof(struct pectin_cs_target, device) == 0 && offsetof(struct pectin_cs_target, shader) == 8 &&
               offsetof(struct pectin_cs_target, output) == 16 && offsetof(struct pectin_cs_target, log) == 24 &&
               offsetof(struct pectin_cs_target, mask) == 32 && offsetof(struct pectin_cs_target, capture) == 40,
               "pectin_cs_target");
struct pectin_cs_passes;
struct pectin_nir_pass;
struct pectin_cs_cache_ops {
   pectin_cs_inspect inspect;
   struct pectin_cs_entry (*allocate)(void *);
   struct pectin_cs_program (*describe)(void *);
   void (*apply)(void *, struct pectin_cs_step, uint32_t shared_bytes);
   bool (*cleanup)(void *, uint8_t pass);
   const struct pectin_cs_analysis *analysis;
   const struct pectin_cs_passes *passes;
   struct pectin_cs_target (*target)(void *, bool);
   void (*open)(void *job, uint8_t kind, struct pectin_nir_pass *);
   bool (*lower)(void *, uint32_t forbidden);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_request) == 80 && _Alignof(struct pectin_cs_request) == 8 &&
               offsetof(struct pectin_cs_request, context) == 0 && offsetof(struct pectin_cs_request, current) == 8 &&
               offsetof(struct pectin_cs_request, output) == 16 && offsetof(struct pectin_cs_request, head) == 24 &&
               offsetof(struct pectin_cs_request, count) == 32 && offsetof(struct pectin_cs_request, name) == 40 &&
               offsetof(struct pectin_cs_request, error) == 48 && offsetof(struct pectin_cs_request, capacity) == 56 &&
               offsetof(struct pectin_cs_request, failed) == 64 && offsetof(struct pectin_cs_request, exact) == 72 &&
               offsetof(struct pectin_cs_request, writes) == 76, "pectin_cs_request");
_Static_assert(sizeof(struct pectin_cs_entry) == 48 && _Alignof(struct pectin_cs_entry) == 8 &&
               offsetof(struct pectin_cs_entry, entry) == 0 && offsetof(struct pectin_cs_entry, next) == 8 &&
               offsetof(struct pectin_cs_entry, ok) == 16 && offsetof(struct pectin_cs_entry, shared) == 24 &&
               offsetof(struct pectin_cs_entry, units) == 32 && offsetof(struct pectin_cs_entry, instructions) == 40,
               "pectin_cs_entry");
_Static_assert(sizeof(struct pectin_cs_program) == 56 && _Alignof(struct pectin_cs_program) == 8 &&
               offsetof(struct pectin_cs_program, variant) == 0 && offsetof(struct pectin_cs_program, shader) == 40 &&
               offsetof(struct pectin_cs_program, shared) == 48, "pectin_cs_program");
_Static_assert(sizeof(struct pectin_cs_cache_ops) == 88 && _Alignof(struct pectin_cs_cache_ops) == 8 &&
               offsetof(struct pectin_cs_cache_ops, inspect) == 0 && offsetof(struct pectin_cs_cache_ops, allocate) == 8 &&
               offsetof(struct pectin_cs_cache_ops, describe) == 16 && offsetof(struct pectin_cs_cache_ops, apply) == 24 &&
               offsetof(struct pectin_cs_cache_ops, cleanup) == 32 && offsetof(struct pectin_cs_cache_ops, analysis) == 40 &&
               offsetof(struct pectin_cs_cache_ops, passes) == 48 && offsetof(struct pectin_cs_cache_ops, target) == 56 &&
               offsetof(struct pectin_cs_cache_ops, open) == 64 && offsetof(struct pectin_cs_cache_ops, lower) == 72 &&
               offsetof(struct pectin_cs_cache_ops, log) == 80,
               "pectin_cs_cache_ops");
void pectin_cs_destroy(struct mfcs_pipeline *, struct variant *head, struct nir_shader *shader, struct mf_device *,
                       pectin_cs_inspect inspect, void (*unlock)(void), void (*release_shader)(void *));
#ifdef PECTIN_COMPILER_COMPARISON
void pectin_cs_release_variants(void *context, pectin_cs_next_variant next, pectin_cs_cache_step perform);
#endif

/* Start each dispatch at {CS_PARAM_BYTES, 0}. Lend the cursor exclusively
 * and process declared buffers in order. Only COPY and CLEAR write scratch. */
struct pectin_cs_scratch {
   uint32_t next, zero;
};
enum {
   PECTIN_CS_CLIENT, PECTIN_CS_COPY, PECTIN_CS_CLEAR, PECTIN_CS_REUSE, PECTIN_CS_TOO_LARGE, PECTIN_CS_UNBOUND,
};
struct pectin_cs_binding {
   uint32_t action, offset, size;
};
_Static_assert(sizeof(struct pectin_cs_scratch) == 8 && _Alignof(struct pectin_cs_scratch) == 4 &&
               offsetof(struct pectin_cs_scratch, next) == 0 && offsetof(struct pectin_cs_scratch, zero) == 4,
               "pectin_cs_scratch");
_Static_assert(sizeof(struct pectin_cs_binding) == 12 && _Alignof(struct pectin_cs_binding) == 4 &&
               offsetof(struct pectin_cs_binding, action) == 0 && offsetof(struct pectin_cs_binding, offset) == 4 &&
               offsetof(struct pectin_cs_binding, size) == 8, "pectin_cs_binding");
/* All groups in a box run the same compiled variant. */
struct pectin_cs_box {
   uint32_t first[3], groups[3], local[3];
   uint32_t bounded, coarsened;
};

struct pectin_cs_plan {
   uint32_t whole[3];   /* whole workgroup size, zero if unsupported */
   uint32_t groups[3];  /* hardware workgroup count after retiling */
   uint32_t grid[3];    /* [[threads_per_grid]] */
   uint32_t count;
   struct pectin_cs_box boxes[8];
};

struct pectin_cs_slice {
   uint32_t base[3], groups[3];
   uint32_t not_first, not_last;
};

struct pectin_cs_result {
   uint64_t us;
   uint32_t slices;
   float us_per_wg, peak_us;
   uint32_t ok;
};

_Static_assert(sizeof(struct pectin_cs_size) == 12 && _Alignof(struct pectin_cs_size) == 4 &&
               offsetof(struct pectin_cs_size, axis) == 0, "pectin_cs_size");
_Static_assert(sizeof(struct pectin_cs_box) == 44 && _Alignof(struct pectin_cs_box) == 4 &&
               offsetof(struct pectin_cs_box, first) == 0 && offsetof(struct pectin_cs_box, groups) == 12 &&
               offsetof(struct pectin_cs_box, local) == 24 && offsetof(struct pectin_cs_box, bounded) == 36 &&
               offsetof(struct pectin_cs_box, coarsened) == 40, "pectin_cs_box");
_Static_assert(sizeof(struct pectin_cs_plan) == 392 && _Alignof(struct pectin_cs_plan) == 4 &&
               offsetof(struct pectin_cs_plan, whole) == 0 && offsetof(struct pectin_cs_plan, groups) == 12 &&
               offsetof(struct pectin_cs_plan, grid) == 24 && offsetof(struct pectin_cs_plan, count) == 36 &&
               offsetof(struct pectin_cs_plan, boxes) == 40, "pectin_cs_plan");
_Static_assert(sizeof(struct pectin_cs_slice) == 32 && _Alignof(struct pectin_cs_slice) == 4 &&
               offsetof(struct pectin_cs_slice, base) == 0 && offsetof(struct pectin_cs_slice, groups) == 12 &&
               offsetof(struct pectin_cs_slice, not_first) == 24 && offsetof(struct pectin_cs_slice, not_last) == 28,
               "pectin_cs_slice");
_Static_assert(sizeof(struct pectin_cs_result) == 24 && _Alignof(struct pectin_cs_result) == 8 &&
               offsetof(struct pectin_cs_result, us) == 0 && offsetof(struct pectin_cs_result, slices) == 8 &&
               offsetof(struct pectin_cs_result, us_per_wg) == 12 && offsetof(struct pectin_cs_result, peak_us) == 16 &&
               offsetof(struct pectin_cs_result, ok) == 20, "pectin_cs_result");

static inline struct pectin_cs_size
cs_size(const uint32_t dims[3])
{
   return (struct pectin_cs_size){ { dims[0], dims[1], dims[2] } };
}

/* The caller owns the context. Each synchronous submission reports elapsed time on success. */
typedef bool (*pectin_cs_submit)(void *context, struct pectin_cs_slice slice, uint64_t *us);
#ifdef PECTIN_COMPILER_COMPARISON
struct pectin_cs_launch {
   struct pectin_cs_box region;
   struct pectin_cs_size physical;
   float us_per_wg, peak_us;
   bool uneven;
   void *context;
   pectin_cs_submit submit;
   struct mf_device *device;
   uint64_t (*last_us)(void);
};
_Static_assert(sizeof(struct pectin_cs_launch) == 104 && _Alignof(struct pectin_cs_launch) == 8 &&
               offsetof(struct pectin_cs_launch, region) == 0 && offsetof(struct pectin_cs_launch, physical) == 44 &&
               offsetof(struct pectin_cs_launch, us_per_wg) == 56 && offsetof(struct pectin_cs_launch, peak_us) == 60 &&
               offsetof(struct pectin_cs_launch, uneven) == 64 && offsetof(struct pectin_cs_launch, context) == 72 &&
               offsetof(struct pectin_cs_launch, submit) == 80 && offsetof(struct pectin_cs_launch, device) == 88 &&
               offsetof(struct pectin_cs_launch, last_us) == 96,
               "pectin_cs_launch");
#endif

/* Run compiled boxes synchronously under the compiler lock. The shadow
 * count includes only successfully acquired references, even on failure. */
enum {
   CS_BEGIN, CS_RECORD, CS_RELEASE_SHADOW, CS_FREE_BUFFERS, CS_INVALIDATE, CS_LOG_DISPATCH, CS_LOG_TEXTURE, CS_LOG_ERROR,
};
/* Supply NULL usage for an unavailable backend or pipeline. Read group
 * counts through the first zero before accessing other dimensions. Project
 * inputs only for a valid plan. Supply a fully initialized AIR record
 * and only active binding lengths. Stage data follows the pectin_cs_stage_key contract.
 * All callbacks are synchronous. Lend disjoint diagnostic storage (at
 * least one writable byte) through unlock. Only active validated
 * storage slots receive a byte span and are bound to the dispatch. */
struct mfcs_texture;
struct mfcs_sampler;
struct mfcs_bindings;
struct pectin_cs_inputs {
   struct pectin_image_block block;
   uint32_t shared, mask;
   const uint32_t *required, *inline_count;
   const uint8_t *dimensions;
   const uint64_t *bits;
};
_Static_assert(sizeof(struct pectin_cs_inputs) == 72 && _Alignof(struct pectin_cs_inputs) == 8 &&
               offsetof(struct pectin_cs_inputs, block) == 0 && offsetof(struct pectin_cs_inputs, shared) == 28 &&
               offsetof(struct pectin_cs_inputs, mask) == 32 && offsetof(struct pectin_cs_inputs, required) == 40 &&
               offsetof(struct pectin_cs_inputs, inline_count) == 48 && offsetof(struct pectin_cs_inputs, dimensions) == 56 &&
               offsetof(struct pectin_cs_inputs, bits) == 64, "pectin_cs_inputs");

struct pectin_cs_locked {
   struct pectin_cs_usage usage;
   uint32_t buffers;
   bool reads_addresses, pending, queued;
};
_Static_assert(sizeof(struct pectin_cs_locked) == 40 && _Alignof(struct pectin_cs_locked) == 4 &&
               offsetof(struct pectin_cs_locked, usage) == 0 && offsetof(struct pectin_cs_locked, buffers) == 32 &&
               offsetof(struct pectin_cs_locked, reads_addresses) == 36 && offsetof(struct pectin_cs_locked, pending) == 37 &&
               offsetof(struct pectin_cs_locked, queued) == 38, "pectin_cs_locked");

/* After preparation, lend exclusive scratch (65536 bytes), the native
 * dispatch and 47 BO wrappers under the compiler lock. The descriptor
 * tables, fetch masks, keys and compiled unit prefix remain live. Rust
 * initializes the first 1128 words before uploading setBytes data. */
struct pectin_cs_resources {
   uint32_t *words;
   const struct mfcs_texture *textures;
   const struct mfcs_buffer *buffers;
   const struct sampler_key *samplers;
   const uint32_t *swizzles;
   const struct rp_unit *units;
   const struct compute_fetches *fetches;
   uint32_t count, written;
   uint16_t width, height;
   bool writes_addresses, logging;
   struct mf_compute_dispatch *dispatch;
   struct mf_bo *scratch, *wrappers;
   char *error;
   size_t capacity;
};
_Static_assert(sizeof(struct pectin_cs_resources) == 112 && _Alignof(struct pectin_cs_resources) == 8 &&
               offsetof(struct pectin_cs_resources, words) == 0 &&
               offsetof(struct pectin_cs_resources, textures) == 8 && offsetof(struct pectin_cs_resources, buffers) == 16 &&
               offsetof(struct pectin_cs_resources, samplers) == 24 && offsetof(struct pectin_cs_resources, swizzles) == 32 &&
               offsetof(struct pectin_cs_resources, units) == 40 && offsetof(struct pectin_cs_resources, fetches) == 48 &&
               offsetof(struct pectin_cs_resources, count) == 56 && offsetof(struct pectin_cs_resources, written) == 60 &&
               offsetof(struct pectin_cs_resources, width) == 64 && offsetof(struct pectin_cs_resources, height) == 66 &&
               offsetof(struct pectin_cs_resources, writes_addresses) == 68 && offsetof(struct pectin_cs_resources, logging) == 69 &&
               offsetof(struct pectin_cs_resources, dispatch) == 72 && offsetof(struct pectin_cs_resources, scratch) == 80 &&
               offsetof(struct pectin_cs_resources, wrappers) == 88 && offsetof(struct pectin_cs_resources, error) == 96 &&
               offsetof(struct pectin_cs_resources, capacity) == 104, "pectin_cs_resources");

/* One selected program and its exclusive timing slots. Rust keeps the
 * planned grid and workgroup boxes local throughout submission. */
struct pectin_cs_selected {
   struct pectin_cs_size physical;
   bool uneven;
   float *estimate, *peak;
   void *context;
   pectin_cs_submit submit;
   struct mf_device *device;
   uint64_t (*last_us)(void);
};
_Static_assert(sizeof(struct pectin_cs_selected) == 64 && _Alignof(struct pectin_cs_selected) == 8 &&
               offsetof(struct pectin_cs_selected, physical) == 0 && offsetof(struct pectin_cs_selected, uneven) == 12 &&
               offsetof(struct pectin_cs_selected, estimate) == 16 && offsetof(struct pectin_cs_selected, peak) == 24 &&
               offsetof(struct pectin_cs_selected, context) == 32 && offsetof(struct pectin_cs_selected, submit) == 40 &&
               offsetof(struct pectin_cs_selected, device) == 48 && offsetof(struct pectin_cs_selected, last_us) == 56,
               "pectin_cs_selected");
struct pectin_cs_launch_ops {
   struct pectin_cs_selected (*select_box)(void *, uint32_t index);
   uint32_t (*last_status)(void);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_launch_ops) == 24 && _Alignof(struct pectin_cs_launch_ops) == 8 &&
               offsetof(struct pectin_cs_launch_ops, select_box) == 0 && offsetof(struct pectin_cs_launch_ops, last_status) == 8 &&
               offsetof(struct pectin_cs_launch_ops, log) == 16, "pectin_cs_launch_ops");

struct pectin_job_view;
struct pectin_shadow_ops;
struct pectin_tmu_binding;
struct pectin_shadow_output;
struct pectin_invalidation;
bool pectin_cs_dispatch(const struct pectin_cs_usage *usage, const struct mfcs_bindings *, const char *name,
                        const uint32_t *groups,
                        const uint32_t *local, const uint32_t *grid, void *context, struct pectin_cs_inputs (*inputs)(void *),
                        float (*half_to_float)(uint16_t),
                        struct pectin_cs_locked (*lock)(void *), void (*unlock)(void), const struct pectin_cs_launch_ops *,
                        struct pectin_cs_request (*begin)(void *, uint32_t, const struct variant_key *),
                        const struct pectin_cs_cache_ops *, const struct pectin_pending_ops *pending,
                        struct pectin_cs_resources (*resources)(void *),
                        const struct pectin_shadow_output *, const struct pectin_shadow_ops *,
                        void (*bind)(void *, uint32_t unit, uint32_t slot, const struct pectin_tmu_binding *));

#ifdef PECTIN_COMPILER_COMPARISON
/* Execute under the compiler lock. The immutable operation table and the
 * native context must outlive all synchronous callbacks. Only declared
 * slots are projected. The parameter upload returns the first variant's
 * unit count (at most MF_CS_MAX_TEXTURES). The request owns that many exclusive
 * slots. Bind receives a completed slot and a borrowed sampler state or
 * a null binding to report a format error without reading the slot.
 *
 * publish installs the read-only mask and bound unit count, then reports
 * whether logging is active. Failed bindings publish zero units and a
 * potentially partial mask. select_box lends a compiled dispatch through
 * record_box, which updates timing even on failure. finish releases only acquired shadows and
 * the two optional allocations. No variant means no uploads or releases. */
struct pectin_cs_buffer_input {
   uint32_t bytes, offset, size;
   bool client;
};
struct pectin_cs_operations {
   struct pectin_cs_buffer_input (*buffer)(void *, uint32_t index);
   void (*bind_buffer)(void *, uint32_t index, struct pectin_cs_binding);
   bool (*bind_used)(void *);
   bool (*publish)(void *, uint64_t read_only, uint32_t units);
   struct pectin_cs_launch (*select_box)(void *, uint32_t index);
   void (*record_box)(void *, uint32_t index, struct pectin_cs_result);
   void (*finish)(void *, uint8_t step, uint32_t index, struct pectin_cs_result);
};
_Static_assert(sizeof(struct pectin_cs_buffer_input) == 16 && _Alignof(struct pectin_cs_buffer_input) == 4 &&
               offsetof(struct pectin_cs_buffer_input, bytes) == 0 && offsetof(struct pectin_cs_buffer_input, offset) == 4 &&
               offsetof(struct pectin_cs_buffer_input, size) == 8 && offsetof(struct pectin_cs_buffer_input, client) == 12,
               "pectin_cs_buffer_input");
_Static_assert(sizeof(struct pectin_cs_operations) == 56 && _Alignof(struct pectin_cs_operations) == 8 &&
               offsetof(struct pectin_cs_operations, buffer) == 0 && offsetof(struct pectin_cs_operations, bind_buffer) == 8 &&
               offsetof(struct pectin_cs_operations, bind_used) == 16 &&
               offsetof(struct pectin_cs_operations, publish) == 24 && offsetof(struct pectin_cs_operations, select_box) == 32 &&
               offsetof(struct pectin_cs_operations, record_box) == 40 && offsetof(struct pectin_cs_operations, finish) == 48,
               "pectin_cs_operations");

bool pectin_cs_preflight(struct pectin_cs_usage, bool pending, bool queued, uint32_t boxes, void *context,
                         bool (*perform)(void *, uint8_t step, uint32_t index, bool read_only));

uint32_t pectin_image_end(uint32_t base, uint32_t width, uint32_t height, uint32_t bytes);
struct pectin_cs_memory pectin_cs_memory(struct pectin_image_block block, struct pectin_cs_size threads,
                                         uint32_t shared, uint32_t mask, const uint32_t *bound, const uint32_t *required);
struct pectin_cs_placement pectin_cs_place(uint32_t shared, const uint16_t lengths[31]);

uint32_t pectin_cs_forbidden(const uint8_t formats[16], uint32_t exact, uint32_t writes, uint32_t raster);

bool pectin_cs_get_variant(const uint8_t key[PECTIN_CS_KEY_BYTES], uint32_t count, void *context,
                           pectin_cs_next_variant next, pectin_cs_cache_step perform,
                           struct pectin_cs_variant (*describe)(void *), bool (*apply)(void *, struct pectin_cs_step));

struct pectin_cs_binding pectin_cs_buffer(struct pectin_cs_scratch *, uint32_t bytes, bool client,
                                           uint32_t offset, uint32_t size, bool used, bool written);

struct pectin_cs_plan pectin_cs_plan(struct pectin_cs_size groups, struct pectin_cs_size threads,
                                      struct pectin_cs_size grid, bool bounded, bool retile_ok,
                                      bool coarsen_ok, bool has_barrier);

/* Preserve graphics/flags.sh contraction. Clang fuses this multiply-add on
 * ARM64 and rounds twice on Intel, which can change the next slice size. */
static inline float
cs_decay(float previous, float top)
{
   return previous + (top - previous) * 0.1f;
}

/* Comparison entry for the original single-box scheduler. */
struct pectin_cs_result pectin_cs_run(struct pectin_cs_box box, struct pectin_cs_size physical,
                                      bool uneven, float us_per_wg, float peak_us,
                                      pectin_cs_submit submit, void *context, float (*decay)(float, float));

/* Comparison entry for the original completion sequence. */
bool pectin_cs_finish(bool ready, uint32_t boxes, uint32_t shadows, uint32_t writes, uint32_t used, bool logging,
                      void *context, struct pectin_cs_result (*run_box)(void *, uint32_t),
                      void (*apply)(void *, uint8_t, uint32_t, struct pectin_cs_result));

bool pectin_cs_compare_variant(const struct variant_key *, struct pectin_cs_request,
                               const struct pectin_cs_cache_ops *);
enum { PECTIN_CS_FAILED, PECTIN_CS_COMPLETE, PECTIN_CS_NO_VARIANT };
/* Comparison entry for dispatch with the simulated compiler lock held. */
uint8_t pectin_cs_dispatch_locked(struct pectin_cs_usage, uint32_t buffers, bool reads_addresses, bool pending,
                                  bool queued, uint32_t boxes, void *context, const struct pectin_cs_operations *,
                                  bool (*prepare)(void *, uint8_t, uint32_t, bool),
                                  void (*bind_storage)(void *, uint32_t),
                                  uint32_t (*params)(void *, uint32_t used),
                                  bool (*view)(void *, uint32_t unit, uint32_t used, struct pectin_job_view *),
                                  bool (*bind)(void *, uint32_t unit, uint32_t slot, bool acquire, uint32_t levels));

#endif
#endif
