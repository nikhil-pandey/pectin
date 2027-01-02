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

struct pectin_cs_size {
   uint32_t axis[3];
};

struct pectin_image_block {
   uint32_t width, height, min_width, min_height, pixel_bytes, base, tile;
};

_Static_assert(sizeof(struct pectin_image_block) == 28 && _Alignof(struct pectin_image_block) == 4 &&
               offsetof(struct pectin_image_block, width) == 0 && offsetof(struct pectin_image_block, height) == 4 &&
               offsetof(struct pectin_image_block, min_width) == 8 && offsetof(struct pectin_image_block, min_height) == 12 &&
               offsetof(struct pectin_image_block, pixel_bytes) == 16 && offsetof(struct pectin_image_block, base) == 20 &&
               offsetof(struct pectin_image_block, tile) == 24, "pectin_image_block");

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

/* Rust walks the private list under the compiler lock, reading the
 * successor before releasing each node during teardown.
 * Lookups keep keys immutable. Teardown frees each record after advancing.
 * The allocator copies the immutable key. Rust links the variant before
 * lowering. Compile consumes the NIR clone on either outcome. */
#define PECTIN_CS_KEY_BYTES 560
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
/* The backend takes the NIR root and borrows the other fields. */
struct pectin_cs_target {
   struct mf_device *device;
   struct nir_shader *shader;
   struct mf_compute_pipeline *output;
   FILE *log;
   uint32_t mask;
};
_Static_assert(sizeof(struct pectin_cs_target) == 40 && _Alignof(struct pectin_cs_target) == 8 &&
               offsetof(struct pectin_cs_target, device) == 0 && offsetof(struct pectin_cs_target, shader) == 8 &&
               offsetof(struct pectin_cs_target, output) == 16 && offsetof(struct pectin_cs_target, log) == 24 &&
               offsetof(struct pectin_cs_target, mask) == 32,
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

_Static_assert(sizeof(struct pectin_cs_size) == 12 && _Alignof(struct pectin_cs_size) == 4 &&
               offsetof(struct pectin_cs_size, axis) == 0, "pectin_cs_size");

static inline struct pectin_cs_size
cs_size(const uint32_t dims[3])
{
   return (struct pectin_cs_size){ { dims[0], dims[1], dims[2] } };
}

/* Supply NULL usage for an unavailable backend or pipeline. Read group
 * counts through the first zero before accessing other dimensions. Project
 * inputs only for a valid plan. Supply a fully initialized AIR record
 * and only active binding lengths. Provide each selected texture handle
 * and sampler validity flag. Initialize bound descriptors, their AIR
 * dimensions and up to eight declared inline sampler words.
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
   struct mf_device *device;
   uint64_t (*last_us)(void);
};
_Static_assert(sizeof(struct pectin_cs_selected) == 56 && _Alignof(struct pectin_cs_selected) == 8 &&
               offsetof(struct pectin_cs_selected, physical) == 0 && offsetof(struct pectin_cs_selected, uneven) == 12 &&
               offsetof(struct pectin_cs_selected, estimate) == 16 && offsetof(struct pectin_cs_selected, peak) == 24 &&
               offsetof(struct pectin_cs_selected, context) == 32 && offsetof(struct pectin_cs_selected, device) == 40 &&
               offsetof(struct pectin_cs_selected, last_us) == 48,
               "pectin_cs_selected");
struct pectin_cs_launch_ops {
   struct pectin_cs_selected (*select_box)(void *, uint32_t index);
   uint32_t (*last_status)(void);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_launch_ops) == 24 && _Alignof(struct pectin_cs_launch_ops) == 8 &&
               offsetof(struct pectin_cs_launch_ops, select_box) == 0 && offsetof(struct pectin_cs_launch_ops, last_status) == 8 &&
               offsetof(struct pectin_cs_launch_ops, log) == 16, "pectin_cs_launch_ops");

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

#endif
