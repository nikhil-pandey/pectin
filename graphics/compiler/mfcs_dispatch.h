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
struct pectin_pending_ops;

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

/* Apply each pass synchronously to the private clone. Optimization passes
 * report progress so Rust can repeat the full sequence until stable. */
enum {
   CS_LOWER_VARS_TO_SSA, CS_COPY_PROP, CS_REMOVE_PHIS, CS_CONSTANT_FOLDING, CS_DEAD_CF,
   CS_DCE, CS_CONVERT_TO_LCSSA, CS_DIVERGENCE_ANALYSIS, CS_REMOVE_DEAD_VARIABLES, CS_ALGEBRAIC, CS_LOWER_RETURNS,
};

struct pectin_cs_passes;
struct pectin_nir_pass;
struct pectin_cs_cache_ops {
   bool (*cleanup)(void *, uint8_t pass);
   const struct pectin_cs_passes *passes;
   void (*open)(void *job, uint8_t kind, struct pectin_nir_pass *);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_cs_cache_ops) == 32 && _Alignof(struct pectin_cs_cache_ops) == 8 &&
               offsetof(struct pectin_cs_cache_ops, cleanup) == 0 && offsetof(struct pectin_cs_cache_ops, passes) == 8 &&
               offsetof(struct pectin_cs_cache_ops, open) == 16 && offsetof(struct pectin_cs_cache_ops, log) == 24,
               "pectin_cs_cache_ops");

#endif
