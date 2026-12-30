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
/* A locked copy borrows the destination and the selected raster levels
 * through the last synchronous callback. A queued submission returns a
 * receipt to store by mip index. Keep the optional receipt array and
 * diagnostic buffer writable and disjoint from all inputs. */
struct mf_surface;
struct mf_bo;
struct mf_miptree;
struct mf_submit_tfu;
struct pectin_shadow_copy {
   const struct mf_surface *destination;
   const struct mf_miptree *tree;
   const uint32_t *offsets, *pitches;
   uint64_t *receipts;
   char *error;
   size_t capacity;
   uint32_t width, height, format, levels;
};
enum { SHADOW_SYNC_FAILED, SHADOW_LEVEL_FAILED, SHADOW_BASE_FAILED };
struct pectin_render_queue;
struct pectin_tfu_ops {
   const struct pectin_render_queue *queue;
   void (*report)(const struct pectin_shadow_copy *, uint8_t failure, uint32_t level, uint32_t width, uint32_t height);
};
_Static_assert(sizeof(struct pectin_shadow_copy) == 72 && _Alignof(struct pectin_shadow_copy) == 8 &&
               offsetof(struct pectin_shadow_copy, destination) == 0 && offsetof(struct pectin_shadow_copy, tree) == 8 &&
               offsetof(struct pectin_shadow_copy, offsets) == 16 && offsetof(struct pectin_shadow_copy, pitches) == 24 &&
               offsetof(struct pectin_shadow_copy, receipts) == 32 && offsetof(struct pectin_shadow_copy, error) == 40 &&
               offsetof(struct pectin_shadow_copy, capacity) == 48 && offsetof(struct pectin_shadow_copy, width) == 56 &&
               offsetof(struct pectin_shadow_copy, height) == 60 && offsetof(struct pectin_shadow_copy, format) == 64 &&
               offsetof(struct pectin_shadow_copy, levels) == 68, "pectin_shadow_copy");
_Static_assert(sizeof(struct pectin_tfu_ops) == 16 && _Alignof(struct pectin_tfu_ops) == 8 &&
               offsetof(struct pectin_tfu_ops, queue) == 0 && offsetof(struct pectin_tfu_ops, report) == 8,
               "pectin_tfu_ops");

/* Under g_lock, lend the copied cursor exclusively. Each slot retains its
 * flag and optional cache pin through fill. The copied state excludes dirty
 * levels, which must be read after waiting for storage. A reader query
 * acquires the receipt. Read the view count only for a zero receipt.
 * Only a pending storage wait can retire readers. No reader pointer or index survives it. */
struct pectin_access;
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
struct pectin_copy_reader {
   void *pass;
   uint64_t receipt;
   const uint32_t *views;
};
_Static_assert(sizeof(struct pectin_copy_reader) == 24 && _Alignof(struct pectin_copy_reader) == 8 &&
               offsetof(struct pectin_copy_reader, pass) == 0 && offsetof(struct pectin_copy_reader, receipt) == 8 &&
               offsetof(struct pectin_copy_reader, views) == 16, "pectin_copy_reader");
struct pectin_copy_ops {
   struct pectin_copy_slot (*slot)(void *context, uint32_t index);
   struct pectin_copy_reader (*reader)(uint32_t index);
   uint32_t (*destination)(void *reader, uint32_t slot);
   struct pectin_access (*access)(void *context, uint32_t index);
   struct pectin_shadow_copy (*copy)(void *context, uint32_t index, bool queued, struct mf_surface *source);
   const struct pectin_tfu_ops *tfu;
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
               offsetof(struct pectin_copy_ops, destination) == 16 && offsetof(struct pectin_copy_ops, access) == 24 &&
               offsetof(struct pectin_copy_ops, copy) == 32 && offsetof(struct pectin_copy_ops, tfu) == 40,
               "pectin_copy_ops");

struct pectin_bo_pool {
   uint32_t size[RP_BO_POOL_MAX];
   uint32_t count, mapped;
};

struct pectin_shadow_key {
   uint64_t gen;
   uint32_t handle, width, height, format, levels;
   uint32_t level_offset[PECTIN_SHADOW_LEVELS], level_pitch[PECTIN_SHADOW_LEVELS];
};

struct mfcs_texture;

struct pectin_mip_store {
   uint64_t next_gen;
   uint32_t offset, stride, width, height, layers, is_2d, raster;
   uint32_t level_width[PECTIN_SHADOW_LEVELS], level_height[PECTIN_SHADOW_LEVELS];
};

struct pectin_shadow_slot {
   uint64_t lru_tick;
   uint32_t handle, offset, surface_id, bytes, pins;
};

struct pectin_shadow_removals {
   uint32_t count;
   uint8_t index[RP_SHADOW_CACHE_MAX]; /* each index is relative to the list after earlier removals */
};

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
/* Hold g_lock throughout each operation. The disjoint tables and counters
 * stay live and exclusive. Each active entry owns a native surface and
 * initialized metadata, including a live destination BO. Each pooled BO
 * has a single owner. The release function consumes C allocations. */
struct pectin_cache_ops {
   struct shadow_cache_ent *(*entries)[RP_SHADOW_CACHE_MAX];
   uint32_t *count;
   uint64_t *bytes;
   struct mf_bo *(*pool)[RP_BO_POOL_MAX];
   uint32_t *pooled;
   const bool *ready;
   struct mf_device *device;
   void (*free)(void *);
};
struct pectin_cache_mip {
   struct pectin_mip_store store;
   const struct mfcs_texture *root;
   uint32_t format, handle;
};
struct pectin_invalidation {
   uint32_t handle, sid;
};
struct pectin_shadow_hold {
   struct shadow_cache_ent **entry;
   struct mf_bo **buffer;
};
_Static_assert(sizeof(struct pectin_cache_ops) == 64 && _Alignof(struct pectin_cache_ops) == 8 &&
               offsetof(struct pectin_cache_ops, entries) == 0 && offsetof(struct pectin_cache_ops, count) == 8 &&
               offsetof(struct pectin_cache_ops, bytes) == 16 && offsetof(struct pectin_cache_ops, pool) == 24 &&
               offsetof(struct pectin_cache_ops, pooled) == 32 && offsetof(struct pectin_cache_ops, ready) == 40 &&
               offsetof(struct pectin_cache_ops, device) == 48 && offsetof(struct pectin_cache_ops, free) == 56,
               "pectin_cache_ops");
_Static_assert(sizeof(struct pectin_cache_mip) == 176 && _Alignof(struct pectin_cache_mip) == 8 &&
               offsetof(struct pectin_cache_mip, store) == 0 && offsetof(struct pectin_cache_mip, root) == 160 &&
               offsetof(struct pectin_cache_mip, format) == 168 && offsetof(struct pectin_cache_mip, handle) == 172,
               "pectin_cache_mip");
_Static_assert(sizeof(struct pectin_invalidation) == 8 && offsetof(struct pectin_invalidation, sid) == 4,
               "pectin_invalidation");
_Static_assert(sizeof(struct pectin_shadow_hold) == 16 && offsetof(struct pectin_shadow_hold, buffer) == 8,
               "pectin_shadow_hold");
void pectin_cache_invalidate(const struct pectin_cache_ops *ops, uint32_t handle, uint32_t sid);

/* Pass release consumes an unqueued job under the same lock. Start lends
 * stationary fields until Rust releases the pass. Each shadow owns one pin
 * or uncached BO through reset. Unused pointer slots are null. */
struct pectin_pass_buffers {
   struct mf_bo *scratch[2];
   struct mf_bo *const *arena;
   uint32_t count;
   struct mf_job *job;
   struct mf_bo *const *visibility;
   void *modes;
   struct mf_job_pool *pool;
   void *wrappers;
};
struct pectin_pass_storage {
   const struct pectin_cache_ops *cache;
   struct pectin_pass_buffers (*start)(void *);
   uint32_t (*count)(void *);
   struct pectin_shadow_hold (*shadow)(void *, uint32_t);
   void (*reset)(void *);
   struct mf_job_pool *const *pools;
   bool *busy;
};
_Static_assert(sizeof(struct pectin_pass_buffers) == 72 && _Alignof(struct pectin_pass_buffers) == 8 &&
               offsetof(struct pectin_pass_buffers, scratch) == 0 && offsetof(struct pectin_pass_buffers, arena) == 16 &&
               offsetof(struct pectin_pass_buffers, count) == 24 && offsetof(struct pectin_pass_buffers, job) == 32 &&
               offsetof(struct pectin_pass_buffers, visibility) == 40 && offsetof(struct pectin_pass_buffers, modes) == 48 &&
               offsetof(struct pectin_pass_buffers, pool) == 56 && offsetof(struct pectin_pass_buffers, wrappers) == 64,
               "pectin_pass_buffers");
_Static_assert(sizeof(struct pectin_pass_storage) == 56 && _Alignof(struct pectin_pass_storage) == 8 &&
               offsetof(struct pectin_pass_storage, cache) == 0 && offsetof(struct pectin_pass_storage, start) == 8 &&
               offsetof(struct pectin_pass_storage, count) == 16 && offsetof(struct pectin_pass_storage, shadow) == 24 &&
               offsetof(struct pectin_pass_storage, reset) == 32 && offsetof(struct pectin_pass_storage, pools) == 40 &&
               offsetof(struct pectin_pass_storage, busy) == 48, "pectin_pass_storage");
void pectin_release_pass(const struct pectin_pass_storage *ops, void *pass);

/* Hold g_lock throughout selection, transfer and publication. Compute
 * lends one writable slot per request. Render lends the entire 32-slot
 * table with its initialized count. The caller retains the selected pin
 * or uncached BO through the last GPU use. Error storage is disjoint. */
struct pectin_shadow_output {
   struct cs_shadow_ref *compute;
   struct rp_shadow *render;
   uint32_t *count;
   char *error;
   size_t capacity;
};
_Static_assert(sizeof(struct pectin_shadow_output) == 40 && _Alignof(struct pectin_shadow_output) == 8 &&
               offsetof(struct pectin_shadow_output, compute) == 0 && offsetof(struct pectin_shadow_output, render) == 8 &&
               offsetof(struct pectin_shadow_output, count) == 16 && offsetof(struct pectin_shadow_output, error) == 24 &&
               offsetof(struct pectin_shadow_output, capacity) == 32, "pectin_shadow_output");
struct pectin_wrappers;
struct pectin_shadow_ops {
   struct pectin_wrappers (*wrappers)(void *context);
   const struct pectin_cache_ops *cache;
   const struct pectin_tfu_ops *tfu;
   void *(*calloc)(size_t, size_t);
   uint64_t *clock;
   struct pectin_shadow_output (*output)(void *);
};
_Static_assert(sizeof(struct pectin_shadow_ops) == 48 && _Alignof(struct pectin_shadow_ops) == 8 &&
               offsetof(struct pectin_shadow_ops, wrappers) == 0 && offsetof(struct pectin_shadow_ops, cache) == 8 &&
               offsetof(struct pectin_shadow_ops, tfu) == 16 && offsetof(struct pectin_shadow_ops, calloc) == 24 &&
               offsetof(struct pectin_shadow_ops, clock) == 32 && offsetof(struct pectin_shadow_ops, output) == 40,
               "pectin_shadow_ops");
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

/* Only the standalone shadow comparison archive exports these operations. */
struct pectin_shadow_transfers {
   uint8_t levels[PECTIN_SHADOW_LEVELS], count;
   bool chain, sync;
};
_Static_assert(sizeof(struct pectin_shadow_transfers) == 18 && _Alignof(struct pectin_shadow_transfers) == 1 &&
               offsetof(struct pectin_shadow_transfers, levels) == 0 && offsetof(struct pectin_shadow_transfers, count) == 15 &&
               offsetof(struct pectin_shadow_transfers, chain) == 16 && offsetof(struct pectin_shadow_transfers, sync) == 17,
               "pectin_shadow_transfers");
/* Validate the surface layout and level count (at most PECTIN_SHADOW_LEVELS) before planning. */
struct pectin_shadow_transfers pectin_shadow_transfers(uint32_t levels, uint32_t mask, bool no_sync);

/* The arrays have 32 slots. Only the indicated prefixes must be initialized.
 * Lookup returns UINT32_MAX for a miss. Budget counts missing texture units. */
uint32_t pectin_job_lookup(const struct pectin_job_view copies[32], uint32_t count, struct pectin_job_view view);
uint32_t pectin_job_budget(const struct pectin_job_view copies[32], uint32_t count,
                           const struct pectin_job_view units[32], uint32_t used);

/* UINT32_MAX means allocate a new BO on take, or destroy the returned BO
 * on give. Otherwise give removes this many buffers from the front. */
uint32_t pectin_bo_take(const struct pectin_bo_pool *pool, uint32_t bytes, bool mapped);
uint32_t pectin_bo_give(const struct pectin_bo_pool *pool, uint32_t bytes);

/* The scratch array describes the cache in order. The planner can compact
 * the scratch slots while selecting the next entry. */
struct pectin_shadow_removals pectin_shadow_invalidate(struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX],
                                                      uint32_t count, uint32_t handle, uint32_t surface_id);

#ifdef PECTIN_COMPILER_COMPARISON
const struct mf_surface *pectin_test_shadow(void *request, const struct pectin_shadow_ops *, const struct mfcs_texture *,
                                            uint32_t format, bool render);
void pectin_test_cache_clear(const struct pectin_cache_ops *ops);
void pectin_test_cache_release(const struct pectin_cache_ops *ops, struct pectin_shadow_hold hold);
void pectin_test_cache_store(const struct pectin_cache_ops *ops, struct pectin_cache_mip mip);
#endif

struct pectin_shadow_key pectin_shadow_key(const struct mfcs_texture *texture, uint32_t format);
struct pectin_copy_mode {
   bool queued, wait;
};
_Static_assert(sizeof(struct pectin_copy_mode) == 2 && _Alignof(struct pectin_copy_mode) == 1 &&
               offsetof(struct pectin_copy_mode, queued) == 0 && offsetof(struct pectin_copy_mode, wait) == 1,
               "pectin_copy_mode");
struct pectin_copy_mode pectin_shadow_mode(bool queue, bool destination_clean, bool source_clean);
/* Supply the lookup result, including UINT32_MAX on a miss. */
struct pectin_shadow_acquisition pectin_shadow_acquire(uint32_t levels, uint32_t dirty, bool render);
uint32_t pectin_shadow_dirty(uint32_t dirty, uint32_t levels);
/* A miss returns UINT32_MAX. A hit returns the levels to refresh. */
uint32_t pectin_shadow_lookup(const struct pectin_shadow_key *cached, const struct pectin_shadow_key *view,
                              uint32_t dirty, uint32_t pins);
/* Zero means evict this entry. Otherwise mark the returned levels dirty. */
uint32_t pectin_shadow_store(const struct pectin_shadow_key *cached, const struct pectin_shadow_key *root,
                             const struct pectin_mip_store *store);
struct pectin_shadow_removals pectin_shadow_evict(struct pectin_shadow_slot slots[RP_SHADOW_CACHE_MAX],
                                                 uint32_t count, uint32_t need, uint32_t handle, uint32_t offset);
bool pectin_shadow_cacheable(uint64_t gen, uint32_t need);
bool pectin_shadow_fits(uint32_t count, uint64_t used, uint32_t bytes);

#endif
