/* Private interface for the Metal compute dispatch planner. */
#ifndef PECTIN_MFCS_DISPATCH_H
#define PECTIN_MFCS_DISPATCH_H

#include <pthread.h>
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

/* The adapter owns this immutable table. Rust attaches the caller's user
 * client or installs a fixture backend under the same compiler lock. */
struct mf_bo;
struct mf_iokit;
struct pectin_cs_state {
   pthread_mutex_t *lock;
   struct mf_device *device;
   struct mf_bo **scratch;
   bool *initialized, *ready;
   FILE **stream;
   struct mf_iokit **client, *iokit;
   const struct pectin_pending_ops *pending;
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_state) == 80 && _Alignof(struct pectin_cs_state) == 8 &&
               offsetof(struct pectin_cs_state, lock) == 0 && offsetof(struct pectin_cs_state, device) == 8 &&
               offsetof(struct pectin_cs_state, scratch) == 16 && offsetof(struct pectin_cs_state, initialized) == 24 &&
               offsetof(struct pectin_cs_state, ready) == 32 && offsetof(struct pectin_cs_state, stream) == 40 &&
               offsetof(struct pectin_cs_state, client) == 48 && offsetof(struct pectin_cs_state, iokit) == 56 &&
               offsetof(struct pectin_cs_state, pending) == 64 && offsetof(struct pectin_cs_state, log) == 72,
               "compiler_ffi/startup.rs");
extern const struct pectin_cs_state pectin_cs_state;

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

/* Rust walks the private list under the compiler lock, reading the
 * successor before releasing each node during teardown.
 * Lookups keep keys immutable. Teardown frees each record after advancing.
 * The allocator copies the immutable key. Rust links the variant before
 * lowering. Compile consumes the NIR clone on either outcome. */
#define PECTIN_CS_KEY_BYTES 560
struct variant;
struct variant_key;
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
   struct pectin_cs_program (*describe)(void *);
   void (*apply)(void *, struct pectin_cs_step, uint32_t shared_bytes);
   bool (*cleanup)(void *, uint8_t pass);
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
_Static_assert(sizeof(struct pectin_cs_program) == 56 && _Alignof(struct pectin_cs_program) == 8 &&
               offsetof(struct pectin_cs_program, variant) == 0 && offsetof(struct pectin_cs_program, shader) == 40 &&
               offsetof(struct pectin_cs_program, shared) == 48, "pectin_cs_program");
_Static_assert(sizeof(struct pectin_cs_cache_ops) == 64 && _Alignof(struct pectin_cs_cache_ops) == 8 &&
               offsetof(struct pectin_cs_cache_ops, describe) == 0 && offsetof(struct pectin_cs_cache_ops, apply) == 8 &&
               offsetof(struct pectin_cs_cache_ops, cleanup) == 16 && offsetof(struct pectin_cs_cache_ops, passes) == 24 &&
               offsetof(struct pectin_cs_cache_ops, target) == 32 && offsetof(struct pectin_cs_cache_ops, open) == 40 &&
               offsetof(struct pectin_cs_cache_ops, lower) == 48 && offsetof(struct pectin_cs_cache_ops, log) == 56,
               "pectin_cs_cache_ops");

#endif
