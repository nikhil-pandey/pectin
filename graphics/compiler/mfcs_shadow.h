/* Private interface for pooled buffers and tiled texture copies in mfcs.c.
 * The caller holds g_lock. Rust borrows initialized metadata only.
 * The native adapter owns the cache table, surfaces and GPU allocations. */
#ifndef PECTIN_MFCS_SHADOW_H
#define PECTIN_MFCS_SHADOW_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define RP_BO_POOL_MAX 24u
#define RP_SHADOW_CACHE_MAX 64u
#define PECTIN_SHADOW_LEVELS 15u

struct pectin_job_view {
   uint32_t handle, offset, pitch, width, height, format, levels;
};
_Static_assert(sizeof(struct pectin_job_view) == 28 && _Alignof(struct pectin_job_view) == 4 &&
               offsetof(struct pectin_job_view, handle) == 0 && offsetof(struct pectin_job_view, offset) == 4 &&
               offsetof(struct pectin_job_view, pitch) == 8 && offsetof(struct pectin_job_view, width) == 12 &&
               offsetof(struct pectin_job_view, height) == 16 && offsetof(struct pectin_job_view, format) == 20 &&
               offsetof(struct pectin_job_view, levels) == 24, "pectin_job_view");
/* The arrays have 32 slots. Only the indicated prefixes must be initialized.
 * Lookup returns UINT32_MAX for a miss. Budget counts missing texture units. */
uint32_t pectin_job_lookup(const struct pectin_job_view copies[32], uint32_t count, struct pectin_job_view view);
uint32_t pectin_job_budget(const struct pectin_job_view copies[32], uint32_t count,
                           const struct pectin_job_view units[32], uint32_t used);

struct pectin_shadow_transfers {
   uint8_t levels[PECTIN_SHADOW_LEVELS], count;
   bool chain, sync;
};
struct pectin_copy_mode {
   bool queued, wait;
};
_Static_assert(sizeof(struct pectin_shadow_transfers) == 18 && _Alignof(struct pectin_shadow_transfers) == 1 &&
               offsetof(struct pectin_shadow_transfers, levels) == 0 && offsetof(struct pectin_shadow_transfers, count) == 15 &&
               offsetof(struct pectin_shadow_transfers, chain) == 16 && offsetof(struct pectin_shadow_transfers, sync) == 17,
               "pectin_shadow_transfers");
_Static_assert(sizeof(struct pectin_copy_mode) == 2 && _Alignof(struct pectin_copy_mode) == 1 &&
               offsetof(struct pectin_copy_mode, queued) == 0 && offsetof(struct pectin_copy_mode, wait) == 1,
               "pectin_copy_mode");
/* Validate the surface layout and level count (at most PECTIN_SHADOW_LEVELS) before planning. */
struct pectin_shadow_transfers pectin_shadow_transfers(uint32_t levels, uint32_t mask, bool no_sync);
struct pectin_copy_mode pectin_shadow_mode(bool queue, bool destination_clean, bool source_clean);

/* Under g_lock, lend the copied cursor exclusively. Each slot retains its
 * flag and optional cache pin through fill. The copied state excludes dirty
 * levels, which must be read after waiting for storage. A reader query
 * acquires the receipt and reports zero views if it is already published.
 * Only wait may retire readers. No reader pointer or index survives it. */
struct shadow_cache_ent;
struct pectin_copy_state {
   uint32_t destination, pending, levels;
   bool ticket, queued_compute, destination_clean, source_clean;
};
struct pectin_copy_slot {
   struct pectin_copy_state state;
   bool *needs_copy;
   struct shadow_cache_ent *entry;
};
struct pectin_copy_ops {
   struct pectin_copy_slot (*slot)(void *context, uint32_t index);
   void *(*reader)(uint32_t index, uint32_t *views);
   uint32_t (*destination)(void *reader, uint32_t slot);
   uint64_t (*retire_step)(void *reader, uint8_t step, uint64_t value);
   void (*wait)(void *context, uint32_t index);
   bool (*fill)(void *context, uint32_t index, bool queued, uint32_t mask);
};
_Static_assert(sizeof(struct pectin_copy_state) == 16 && _Alignof(struct pectin_copy_state) == 4 &&
               offsetof(struct pectin_copy_state, destination) == 0 && offsetof(struct pectin_copy_state, pending) == 4 &&
               offsetof(struct pectin_copy_state, levels) == 8 && offsetof(struct pectin_copy_state, ticket) == 12 &&
               offsetof(struct pectin_copy_state, queued_compute) == 13 &&
               offsetof(struct pectin_copy_state, destination_clean) == 14 &&
               offsetof(struct pectin_copy_state, source_clean) == 15, "pectin_copy_state");
_Static_assert(sizeof(struct pectin_copy_slot) == 32 && _Alignof(struct pectin_copy_slot) == 8 &&
               offsetof(struct pectin_copy_slot, state) == 0 && offsetof(struct pectin_copy_slot, needs_copy) == 16 &&
               offsetof(struct pectin_copy_slot, entry) == 24, "pectin_copy_slot");
_Static_assert(sizeof(struct pectin_copy_ops) == 48 && _Alignof(struct pectin_copy_ops) == 8 &&
               offsetof(struct pectin_copy_ops, slot) == 0 && offsetof(struct pectin_copy_ops, reader) == 8 &&
               offsetof(struct pectin_copy_ops, destination) == 16 && offsetof(struct pectin_copy_ops, retire_step) == 24 &&
               offsetof(struct pectin_copy_ops, wait) == 32 && offsetof(struct pectin_copy_ops, fill) == 40,
               "pectin_copy_ops");
bool pectin_copy_shadows(uint32_t *copied, uint32_t count, void *context, const struct pectin_copy_ops *ops);

struct pectin_bo_pool {
   uint32_t size[RP_BO_POOL_MAX];
   uint32_t count, mapped;
};

/* UINT32_MAX means allocate a new BO on take, or destroy the returned BO
 * on give. Otherwise give removes this many buffers from the front. */
uint32_t pectin_bo_take(const struct pectin_bo_pool *pool, uint32_t bytes, bool mapped);
uint32_t pectin_bo_give(const struct pectin_bo_pool *pool, uint32_t bytes);

struct pectin_shadow_key {
   uint64_t gen;
   uint32_t handle, width, height, format, levels;
   uint32_t level_offset[PECTIN_SHADOW_LEVELS], level_pitch[PECTIN_SHADOW_LEVELS];
};

struct mfcs_texture;
struct pectin_shadow_key pectin_shadow_key(const struct mfcs_texture *texture, uint32_t format);

enum { PECTIN_SHADOW_CACHED, PECTIN_SHADOW_SINGLE, PECTIN_SHADOW_CHAIN, PECTIN_SHADOW_INVALID };
struct pectin_shadow_acquisition {
   uint32_t copy_now;
   uint8_t layout;
   bool deferred, hit;
};
_Static_assert(sizeof(struct pectin_shadow_acquisition) == 8 && _Alignof(struct pectin_shadow_acquisition) == 4 &&
               offsetof(struct pectin_shadow_acquisition, copy_now) == 0 &&
               offsetof(struct pectin_shadow_acquisition, layout) == 4 &&
               offsetof(struct pectin_shadow_acquisition, deferred) == 5 &&
               offsetof(struct pectin_shadow_acquisition, hit) == 6, "pectin_shadow_acquisition");
/* Supply the lookup result, including UINT32_MAX on a miss. */
struct pectin_shadow_acquisition pectin_shadow_acquire(uint32_t levels, uint32_t dirty, bool render);

/* Execute a selection under g_lock with its native source and destination.
 * Layout, wrap, allocate and fill return success. Prepare evicts as needed
 * and returns whether to try insertion. All other results are ignored.
 * The callback retains no borrowed data after the call. */
enum {
   SHADOW_MISS, SHADOW_LAYOUT_CHAIN, SHADOW_LAYOUT_ERROR, SHADOW_WRAP, SHADOW_BIND_ERROR,
   SHADOW_PREPARE, SHADOW_ALLOCATE, SHADOW_MEMORY_ERROR, SHADOW_FILL, SHADOW_INVALIDATE,
   SHADOW_RECYCLE, SHADOW_PIN, SHADOW_HIT, SHADOW_INSERT,
};
typedef bool (*pectin_shadow_step)(void *context, uint8_t step);
bool pectin_shadow_execute(const struct pectin_shadow_acquisition *plan, void *context, pectin_shadow_step perform);

struct pectin_mip_store {
   uint64_t next_gen;
   uint32_t offset, stride, width, height, layers, is_2d, raster;
   uint32_t level_width[PECTIN_SHADOW_LEVELS], level_height[PECTIN_SHADOW_LEVELS];
};

uint32_t pectin_shadow_dirty(uint32_t dirty, uint32_t levels);
/* A miss returns UINT32_MAX. A hit returns the levels to refresh. */
uint32_t pectin_shadow_lookup(const struct pectin_shadow_key *cached, const struct pectin_shadow_key *view,
                              uint32_t dirty, uint32_t pins);
/* Zero means evict this entry. Otherwise mark the returned levels dirty. */
uint32_t pectin_shadow_store(const struct pectin_shadow_key *cached, const struct pectin_shadow_key *root,
                             const struct pectin_mip_store *store);

struct pectin_shadow_slot {
   uint64_t lru_tick;
   uint32_t handle, offset, surface_id, bytes, pins;
};

struct pectin_shadow_removals {
   uint32_t count;
   uint8_t index[RP_SHADOW_CACHE_MAX]; /* each index is relative to the list after earlier removals */
};

/* The locked table has distinct, initialized entries followed by nulls.
 * Rust borrows only the prefix preceding dst, checked in mfcs.c. Selection
 * sets slot to UINT32_MAX on a miss. Mip stores borrow the table exclusively
 * and use the store dimensions as scratch until the removal plan returns. */
struct pectin_shadow_acquisition pectin_shadow_select(struct shadow_cache_ent *const entries[RP_SHADOW_CACHE_MAX],
                                                     uint32_t count, const struct pectin_shadow_key *view,
                                                     bool render, uint32_t *slot);
struct pectin_shadow_removals pectin_shadow_store_mip(struct shadow_cache_ent *entries[RP_SHADOW_CACHE_MAX],
                                                     uint32_t count, uint32_t handle,
                                                     const struct pectin_shadow_key *root, struct pectin_mip_store *store);
void pectin_shadow_pin(struct shadow_cache_ent *entry, uint64_t *clock, const struct pectin_shadow_acquisition *plan);
void pectin_shadow_finish(struct shadow_cache_ent *entry, bool success, uint32_t remaining);
/* Detach returns true when no pins remain and native storage may be freed.
 * On final unpin, remove an abandoned entry from the table or recycle an
 * already detached allocation directly. */
bool pectin_shadow_detach(struct shadow_cache_ent *entry);
enum { PECTIN_SHADOW_KEEP, PECTIN_SHADOW_REMOVE, PECTIN_SHADOW_RECYCLE };
uint8_t pectin_shadow_unpin(struct shadow_cache_ent *entry);

/* The scratch array describes the cache in order. The planner can compact
 * the scratch slots while selecting the next entry. */
struct pectin_shadow_removals pectin_shadow_evict(struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX],
                                                 uint32_t count, uint32_t need, uint32_t handle, uint32_t offset);
struct pectin_shadow_removals pectin_shadow_invalidate(struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX],
                                                      uint32_t count, uint32_t handle, uint32_t surface_id);
bool pectin_shadow_cacheable(uint64_t gen, uint32_t need);
bool pectin_shadow_fits(uint32_t count, uint64_t used, uint32_t bytes);

_Static_assert(sizeof(struct pectin_bo_pool) == 104 && _Alignof(struct pectin_bo_pool) == 4 &&
               offsetof(struct pectin_bo_pool, size) == 0 && offsetof(struct pectin_bo_pool, count) == 96 &&
               offsetof(struct pectin_bo_pool, mapped) == 100, "pectin_bo_pool");
_Static_assert(sizeof(struct pectin_shadow_key) == 152 && _Alignof(struct pectin_shadow_key) == 8 &&
               offsetof(struct pectin_shadow_key, gen) == 0 && offsetof(struct pectin_shadow_key, handle) == 8 &&
               offsetof(struct pectin_shadow_key, width) == 12 && offsetof(struct pectin_shadow_key, height) == 16 &&
               offsetof(struct pectin_shadow_key, format) == 20 && offsetof(struct pectin_shadow_key, levels) == 24 &&
               offsetof(struct pectin_shadow_key, level_offset) == 28 &&
               offsetof(struct pectin_shadow_key, level_pitch) == 88, "pectin_shadow_key");
_Static_assert(sizeof(struct pectin_mip_store) == 160 && _Alignof(struct pectin_mip_store) == 8 &&
               offsetof(struct pectin_mip_store, next_gen) == 0 && offsetof(struct pectin_mip_store, offset) == 8 &&
               offsetof(struct pectin_mip_store, stride) == 12 && offsetof(struct pectin_mip_store, width) == 16 &&
               offsetof(struct pectin_mip_store, height) == 20 && offsetof(struct pectin_mip_store, layers) == 24 &&
               offsetof(struct pectin_mip_store, is_2d) == 28 && offsetof(struct pectin_mip_store, raster) == 32 &&
               offsetof(struct pectin_mip_store, level_width) == 36 &&
               offsetof(struct pectin_mip_store, level_height) == 96, "pectin_mip_store");
_Static_assert(sizeof(struct pectin_shadow_slot) == 32 && _Alignof(struct pectin_shadow_slot) == 8 &&
               offsetof(struct pectin_shadow_slot, lru_tick) == 0 && offsetof(struct pectin_shadow_slot, handle) == 8 &&
               offsetof(struct pectin_shadow_slot, offset) == 12 && offsetof(struct pectin_shadow_slot, surface_id) == 16 &&
               offsetof(struct pectin_shadow_slot, bytes) == 20 && offsetof(struct pectin_shadow_slot, pins) == 24,
               "pectin_shadow_slot");
_Static_assert(sizeof(struct pectin_shadow_removals) == 68 && _Alignof(struct pectin_shadow_removals) == 4 &&
               offsetof(struct pectin_shadow_removals, count) == 0 &&
               offsetof(struct pectin_shadow_removals, index) == 4, "pectin_shadow_removals");

#endif
