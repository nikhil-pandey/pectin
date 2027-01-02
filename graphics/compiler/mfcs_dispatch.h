/* Private interface for the Metal compute dispatch planner. */
#ifndef PECTIN_MFCS_DISPATCH_H
#define PECTIN_MFCS_DISPATCH_H

#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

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
   struct mf_iokit **client, *iokit;
   const struct pectin_pending_ops *pending;
};
_Static_assert(sizeof(struct pectin_cs_state) == 64 && _Alignof(struct pectin_cs_state) == 8 &&
               offsetof(struct pectin_cs_state, lock) == 0 && offsetof(struct pectin_cs_state, device) == 8 &&
               offsetof(struct pectin_cs_state, scratch) == 16 && offsetof(struct pectin_cs_state, initialized) == 24 &&
               offsetof(struct pectin_cs_state, ready) == 32 && offsetof(struct pectin_cs_state, client) == 40 &&
               offsetof(struct pectin_cs_state, iokit) == 48 && offsetof(struct pectin_cs_state, pending) == 56,
               "compiler_ffi/startup.rs");
extern const struct pectin_cs_state pectin_cs_state;

#endif
