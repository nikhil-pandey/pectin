/* Private interface for pooled buffers and tiled texture copies in the Metal compiler.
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
struct mf_surface;
struct mf_bo;
struct pectin_render_queue;
struct shadow_cache_ent;
struct rp_shadow;

/* The compiler lock pins every published slot and both cursors through
 * release. A copy owns a distinct array of receipts indexed by mip level. */
struct pectin_pass_shadows {
   struct rp_shadow *slots;
   uint32_t *count, *copied;
};
_Static_assert(sizeof(struct pectin_pass_shadows) == 24 && _Alignof(struct pectin_pass_shadows) == 8 &&
               offsetof(struct pectin_pass_shadows, slots) == 0 && offsetof(struct pectin_pass_shadows, count) == 8 &&
               offsetof(struct pectin_pass_shadows, copied) == 16, "pectin_pass_shadows");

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
   struct pectin_pass_shadows (*shadows)(void *);
   struct mf_job_pool *const *pools;
   bool *busy;
};
_Static_assert(sizeof(struct pectin_pass_buffers) == 72 && _Alignof(struct pectin_pass_buffers) == 8 &&
               offsetof(struct pectin_pass_buffers, scratch) == 0 && offsetof(struct pectin_pass_buffers, arena) == 16 &&
               offsetof(struct pectin_pass_buffers, count) == 24 && offsetof(struct pectin_pass_buffers, job) == 32 &&
               offsetof(struct pectin_pass_buffers, visibility) == 40 && offsetof(struct pectin_pass_buffers, modes) == 48 &&
               offsetof(struct pectin_pass_buffers, pool) == 56 && offsetof(struct pectin_pass_buffers, wrappers) == 64,
               "pectin_pass_buffers");
_Static_assert(sizeof(struct pectin_pass_storage) == 40 && _Alignof(struct pectin_pass_storage) == 8 &&
               offsetof(struct pectin_pass_storage, cache) == 0 && offsetof(struct pectin_pass_storage, start) == 8 &&
               offsetof(struct pectin_pass_storage, shadows) == 16 && offsetof(struct pectin_pass_storage, pools) == 24 &&
               offsetof(struct pectin_pass_storage, busy) == 32, "pectin_pass_storage");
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
   const struct pectin_render_queue *queue;
   void *(*calloc)(size_t, size_t);
   uint64_t *clock;
   struct pectin_shadow_output (*output)(void *);
};
_Static_assert(sizeof(struct pectin_shadow_ops) == 48 && _Alignof(struct pectin_shadow_ops) == 8 &&
               offsetof(struct pectin_shadow_ops, wrappers) == 0 && offsetof(struct pectin_shadow_ops, cache) == 8 &&
               offsetof(struct pectin_shadow_ops, queue) == 16 && offsetof(struct pectin_shadow_ops, calloc) == 24 &&
               offsetof(struct pectin_shadow_ops, clock) == 32 && offsetof(struct pectin_shadow_ops, output) == 40,
               "pectin_shadow_ops");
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

#endif
