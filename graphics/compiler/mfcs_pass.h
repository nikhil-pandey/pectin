/* Private layout decisions for Metal passes. The caller owns the buffers. */
#ifndef PECTIN_MFCS_PASS_H
#define PECTIN_MFCS_PASS_H

#include "mfcs.h"
#include "mfv3d.h"

_Static_assert(MFCS_MAX_BUFFERS == 31 && sizeof(struct mfcs_buffer) == 48 && _Alignof(struct mfcs_buffer) == 8 &&
               offsetof(struct mfcs_buffer, handle) == 0 && offsetof(struct mfcs_buffer, va) == 4 &&
               offsetof(struct mfcs_buffer, offset) == 8 && offsetof(struct mfcs_buffer, size) == 12 &&
               offsetof(struct mfcs_buffer, surface_id) == 32 && offsetof(struct mfcs_buffer, owned_bo) == 36 &&
               offsetof(struct mfcs_buffer, bytes) == 16 && offsetof(struct mfcs_buffer, bytes_len) == 24 &&
               offsetof(struct mfcs_buffer, attr_stride) == 28 && offsetof(struct mfcs_buffer, contents) == 40,
               "render stage buffer");
struct pectin_pass_job {
   uint32_t targets, samples, layers, jobs;
   bool depth_stencil;
};
struct pectin_fixed_layout {
   uint32_t vertex_bytes;
   uint8_t index_bytes;
   bool strip, valid;
};
_Static_assert(sizeof(struct pectin_fixed_layout) == 8 && _Alignof(struct pectin_fixed_layout) == 4 &&
               offsetof(struct pectin_fixed_layout, vertex_bytes) == 0 && offsetof(struct pectin_fixed_layout, index_bytes) == 4 &&
               offsetof(struct pectin_fixed_layout, strip) == 5 && offsetof(struct pectin_fixed_layout, valid) == 6,
               "pectin_fixed_layout");
/* Lend the pass's exclusive job and retained draw records for synchronous
 * coverage. BO mappings and successful mirror lookups remain live throughout.
 * Only referenced positions, indices and transforms need initialized bytes. */
struct rp_qc_bounds;
struct pectin_pass_bounds {
   struct pectin_pass_job shape;
   uint32_t width, height, count;
   bool bbox_only;
   const struct rp_qc_bounds *draws;
   struct mf_job *job;
   bool *tile_cover;
   mfrp_ws_lookup lookup;
   void *context;
};
_Static_assert(sizeof(struct pectin_pass_bounds) == 80 && _Alignof(struct pectin_pass_bounds) == 8 &&
               offsetof(struct pectin_pass_bounds, shape) == 0 && offsetof(struct pectin_pass_bounds, width) == 20 &&
               offsetof(struct pectin_pass_bounds, height) == 24 && offsetof(struct pectin_pass_bounds, count) == 28 &&
               offsetof(struct pectin_pass_bounds, bbox_only) == 32 && offsetof(struct pectin_pass_bounds, draws) == 40 &&
               offsetof(struct pectin_pass_bounds, job) == 48 && offsetof(struct pectin_pass_bounds, tile_cover) == 56 &&
               offsetof(struct pectin_pass_bounds, lookup) == 64 &&
               offsetof(struct pectin_pass_bounds, context) == 72, "WindowServer draw bounds");
bool pectin_bound_draws(const struct pectin_pass_bounds *);

_Static_assert(sizeof(struct pectin_pass_job) == 20 && _Alignof(struct pectin_pass_job) == 4 &&
               offsetof(struct pectin_pass_job, targets) == 0 && offsetof(struct pectin_pass_job, samples) == 4 &&
               offsetof(struct pectin_pass_job, layers) == 8 && offsetof(struct pectin_pass_job, jobs) == 12 &&
               offsetof(struct pectin_pass_job, depth_stencil) == 16, "pectin_pass_job");
#define RP_MAX_POOLS 16
struct pectin_access {
   uint32_t handle, offset, surface_id;
   bool shared_read;
};
_Static_assert(sizeof(struct pectin_access) == 16 && _Alignof(struct pectin_access) == 4 &&
               offsetof(struct pectin_access, handle) == 0 && offsetof(struct pectin_access, offset) == 4 &&
               offsetof(struct pectin_access, surface_id) == 8 && offsetof(struct pectin_access, shared_read) == 12,
               "pectin_access");
_Static_assert(sizeof(struct mf_bo) == 72 && _Alignof(struct mf_bo) == 8 &&
               offsetof(struct mf_bo, handle) == 0 && offsetof(struct mf_bo, offset) == 4 &&
               offsetof(struct mf_bo, size) == 8 && offsetof(struct mf_bo, map) == 16 && offsetof(struct mf_bo, no_sync) == 24 &&
               offsetof(struct mf_bo, no_post_sync) == 25 && offsetof(struct mf_bo, shared_read) == 27 &&
               offsetof(struct mf_bo, binning) == 28 && offsetof(struct mf_bo, upload_bytes) == 32 &&
               offsetof(struct mf_bo, name) == 36 && offsetof(struct mf_bo, surface_id) == 68,
               "render buffer wrapper");
/* A pass lends a stationary head slot to Rust. Only the locked pass
 * mutates the linked list. The native allocator returns an empty chunk
 * with storage for cap BOs, or NULL, without touching the list. */
struct rp_chunk;
struct pectin_wrappers {
   struct rp_chunk **head;
   struct rp_chunk *(*allocate)(void);
};
_Static_assert(sizeof(struct pectin_wrappers) == 16 && _Alignof(struct pectin_wrappers) == 8 &&
               offsetof(struct pectin_wrappers, head) == 0 && offsetof(struct pectin_wrappers, allocate) == 8,
               "pectin_wrappers");

/* Under the compiler lock, retire the oldest pass before freeing it.
 * Reads return the queue receipt or fault. Copy and render completion
 * return success. Arguments carry the render sequence, store success
 * or ticket fault respectively. All callbacks return synchronously. */
enum {
   RP_RETIRE_CLEAR_FAULT, RP_RETIRE_COPIES, RP_RETIRE_RECEIPT, RP_RETIRE_SUBMIT,
   RP_RETIRE_RENDER, RP_RETIRE_MARK, RP_RETIRE_INVALIDATE, RP_RETIRE_READ_FAULT,
   RP_RETIRE_FAIL, RP_RETIRE_DEQUEUE,
};
typedef uint64_t (*pectin_retire_step)(void *pass, uint8_t step, uint64_t value);
/* The caller holds the compiler lock across scans and retirement.
 * Each pass lends its wrapper chunks (up to 128 initialized entries)
 * and copied shadows. Only waits may remove earlier jobs. Receipt blocks
 * contain MFCS_MAX_LEVELS entries and are exclusive through copy checks.
 * Dequeue precedes release, which frees the pass. A null ticket drains
 * the whole queue. A non-null ticket remains live throughout the call. */
struct pectin_chunk {
   const void *current;
   const struct mf_bo *bindings;
   uint32_t count;
};
struct pectin_cache_targets {
   const struct mf_rt_target (*colors)[8];
   uint32_t count, sid;
};
_Static_assert(sizeof(struct pectin_cache_targets) == 16 && _Alignof(struct pectin_cache_targets) == 8 &&
               offsetof(struct pectin_cache_targets, colors) == 0 && offsetof(struct pectin_cache_targets, count) == 8 &&
               offsetof(struct pectin_cache_targets, sid) == 12,
               "pectin_cache_targets");
/* The compiler lock protects the current IOKit client slot. */
struct mf_iokit;
struct pectin_render_queue {
   struct mf_device *device;
   struct mf_iokit *const *client;
};
struct pectin_submission {
   const struct mf_submit_cl *commands;
   bool post;
};
_Static_assert(sizeof(struct pectin_render_queue) == 16 && _Alignof(struct pectin_render_queue) == 8 &&
               offsetof(struct pectin_render_queue, device) == 0 && offsetof(struct pectin_render_queue, client) == 8,
               "pectin_render_queue");
_Static_assert(sizeof(struct pectin_submission) == 16 && _Alignof(struct pectin_submission) == 8 &&
               offsetof(struct pectin_submission, commands) == 0 && offsetof(struct pectin_submission, post) == 8,
               "pectin_submission");
/* The recording thread owns the output slot and color attachments.
 * A bound first target keeps its writable BO through this update. */
void pectin_track_output(struct mfrp_output *slot, struct mfrp_output output, uint32_t colors,
                         struct mf_bo *const *first);
_Static_assert(sizeof(struct mfrp_output) == 32 && _Alignof(struct mfrp_output) == 8 &&
               offsetof(struct mfrp_output, sid) == 0 && offsetof(struct mfrp_output, handle) == 4 &&
               offsetof(struct mfrp_output, width) == 8 && offsetof(struct mfrp_output, height) == 12 &&
               offsetof(struct mfrp_output, pitch) == 16, "mfrp_output");
_Static_assert(offsetof(struct mfrp_output, damage) == 24, "damage sink");
/* The locked pass retains its output and first job target. Read the
 * bounds only for a partial store. A tracked output retains its damage
 * lock and table through dequeue. */
struct pectin_damage {
   struct pectin_pass_job job;
   bool failed;
   uint32_t width, height;
   const struct mfrp_output *output;
   const struct mf_rect *bounds;
   const struct mf_rt_target *target;
};
_Static_assert(sizeof(struct mfrp_damage) == 32 && _Alignof(struct mfrp_damage) == 8 &&
               offsetof(struct mfrp_damage, table) == 0 && offsetof(struct mfrp_damage, lock) == 8 &&
               offsetof(struct mfrp_damage, acquire) == 16 && offsetof(struct mfrp_damage, release) == 24,
               "mfrp_damage");
_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12, "mf_rect");
_Static_assert(sizeof(struct pectin_damage) == 56 && _Alignof(struct pectin_damage) == 8 &&
               offsetof(struct pectin_damage, job) == 0 && offsetof(struct pectin_damage, failed) == 20 &&
               offsetof(struct pectin_damage, width) == 24 && offsetof(struct pectin_damage, height) == 28 &&
               offsetof(struct pectin_damage, output) == 32 && offsetof(struct pectin_damage, bounds) == 40 &&
               offsetof(struct pectin_damage, target) == 48, "pectin_damage");
struct pectin_pass_storage;
struct pectin_pending_ops {
   uint32_t (*count)(void);
   bool (*server)(void);
   void *(*at)(uint32_t index);
   uint32_t (*output)(uint32_t index);
   struct pectin_chunk (*chunk)(void *, const void *previous, bool waits);
   pectin_retire_step perform;
   const struct pectin_pass_storage *storage;
   const struct pectin_render_queue *queue;
   struct pectin_cache_targets (*targets)(void *);
   struct pectin_damage (*damage)(void *);
   bool (*outstanding)(const void *ticket);
   struct pectin_submission (*submission)(void *);
};
_Static_assert(sizeof(struct pectin_chunk) == 24 && offsetof(struct pectin_chunk, bindings) == 8 &&
               offsetof(struct pectin_chunk, count) == 16, "pectin_chunk");
_Static_assert(sizeof(struct pectin_pending_ops) == 96 && _Alignof(struct pectin_pending_ops) == 8 &&
               offsetof(struct pectin_pending_ops, count) == 0 && offsetof(struct pectin_pending_ops, server) == 8 &&
               offsetof(struct pectin_pending_ops, at) == 16 && offsetof(struct pectin_pending_ops, output) == 24 &&
               offsetof(struct pectin_pending_ops, chunk) == 32 && offsetof(struct pectin_pending_ops, perform) == 40 &&
               offsetof(struct pectin_pending_ops, storage) == 48 && offsetof(struct pectin_pending_ops, queue) == 56 &&
               offsetof(struct pectin_pending_ops, targets) == 64 && offsetof(struct pectin_pending_ops, damage) == 72 &&
               offsetof(struct pectin_pending_ops, outstanding) == 80 &&
               offsetof(struct pectin_pending_ops, submission) == 88,
               "pectin_pending_ops");
void pectin_pending_drain(const struct pectin_pending_ops *ops, const void *ticket);
void pectin_pending_wait(const struct pectin_pending_ops *ops, struct pectin_access access);
bool pectin_pending_idle(const struct pectin_pending_ops *ops, uint32_t handle);

enum { RP_MAX_COUNTERS = 32768, RP_BO_COUNTERS = 1024, RP_COUNTER_BYTES = 65536 };
/* The caller holds the compiler lock and lends the pass slots exclusively.
 * Draw requests supply both selected and at. Each non-null BO mapping covers
 * RP_COUNTER_BYTES. Error storage is writable when error_size is positive. */
struct pectin_counter_storage {
   struct mf_device *device;
   uint8_t **modes;
   struct mf_bo *(*buffers)[RP_MAX_COUNTERS / RP_BO_COUNTERS];
   struct mf_bo **selected;
   uint32_t *at;
   void *(*calloc)(size_t count, size_t size);
   char *error;
   size_t error_size;
   bool enabled;
};
_Static_assert(sizeof(struct pectin_counter_storage) == 72 && _Alignof(struct pectin_counter_storage) == 8 &&
               offsetof(struct pectin_counter_storage, device) == 0 && offsetof(struct pectin_counter_storage, modes) == 8 &&
               offsetof(struct pectin_counter_storage, buffers) == 16 && offsetof(struct pectin_counter_storage, selected) == 24 &&
               offsetof(struct pectin_counter_storage, at) == 32 && offsetof(struct pectin_counter_storage, calloc) == 40 &&
               offsetof(struct pectin_counter_storage, error) == 48 && offsetof(struct pectin_counter_storage, error_size) == 56 &&
               offsetof(struct pectin_counter_storage, enabled) == 64, "pectin_counter_storage");
bool pectin_select_counter(const struct pectin_counter_storage *, uint32_t offset, size_t size, int boolean);
enum {
   PECTIN_PASS_READY,
   PECTIN_PASS_UNUSED,
   PECTIN_PASS_SAMPLES,
   PECTIN_PASS_LAYERS,
   PECTIN_PASS_MULTISAMPLE_ARRAY,
   PECTIN_PASS_XR,
   PECTIN_PASS_UNSUPPORTED,
   PECTIN_PASS_NO_MEMORY,
   PECTIN_PASS_ALIGNMENT,
   PECTIN_PASS_LAYER_STRIDE,
   PECTIN_PASS_MISSING_RESOLVE,
   PECTIN_PASS_SINGLE_SAMPLE_RESOLVE,
   PECTIN_PASS_UNRESOLVABLE,
   PECTIN_PASS_RESOLVE_ALIGNMENT,
   PECTIN_PASS_ZS_FORMAT,
   PECTIN_PASS_ZS_MEMORY,
};

struct pectin_pass {
   uint32_t width, height, samples, layers;
   uint8_t zs_format;
   bool has_depth, has_stencil, zs_on;
   uint8_t status;
};

/* The encoder owns two initialized, disjoint aspect pairs and scratch slots.
 * Store changes update the pass and the active job before either is reused. */
bool pectin_set_aspect_store(struct mf_zs_target (*pass)[2], struct mf_zs_target (*job)[2],
                             struct mf_bo *const (*scratch)[2], uint8_t stencil, bool store);
/* Supply disjoint color and resolve arrays for count targets (at most eight),
 * or NULL for count zero. Only a valid request calls lock. It returns the
 * active job's array and count with g_lock held. Rust unlocks after both updates. */
bool pectin_set_color_store(struct mf_rt_target *pass, const struct mf_surface *resolves, uint32_t count,
                            uint32_t index, bool store, bool resolve, void *context,
                            struct mf_rt_target *(*lock)(void *, uint32_t *), void (*unlock)(void),
                            char *error, size_t size);

/* The immutable descriptor and all callbacks remain live until return.
 * Successful allocation takes the compiler lock and supplies the wrapper
 * list, eight zeroed color slots, eight resolves and two depth/stencil
 * slots. Only the current pass accesses these outputs. Retire older passes
 * before retrying a pool. Copy all borrowed targets during the call and
 * release or commit the partial pass before unlocking. */
struct pectin_begin_view {
   struct pectin_wrappers wrappers;
   struct mf_rt_target *colors;
   struct mf_surface *resolves;
   struct mf_zs_target *aspects;
   struct mfrp_pass *pass;
};
/* Borrow disjoint fields of the locked pass. The embedded job stays at
 * its original address across splits. All retained BOs outlive the job. */
struct pectin_job_targets {
   struct mf_device *device;
   struct mf_job *job;
   struct mf_job_pool **pool;
   struct mf_rt_target (*colors)[MFRP_MAX_RTS];
   const struct mf_zs_target (*aspects)[2];
   uint32_t *count, *jobs;
   float *depth;
   uint8_t *stencil;
   uint32_t width, height, samples, layers, format;
   bool zs;
};
_Static_assert(sizeof(struct pectin_job_targets) == 96 && _Alignof(struct pectin_job_targets) == 8 &&
               offsetof(struct pectin_job_targets, device) == 0 && offsetof(struct pectin_job_targets, job) == 8 &&
               offsetof(struct pectin_job_targets, pool) == 16 && offsetof(struct pectin_job_targets, colors) == 24 &&
               offsetof(struct pectin_job_targets, aspects) == 32 && offsetof(struct pectin_job_targets, count) == 40 &&
               offsetof(struct pectin_job_targets, jobs) == 48 && offsetof(struct pectin_job_targets, depth) == 56 &&
               offsetof(struct pectin_job_targets, stencil) == 64 && offsetof(struct pectin_job_targets, width) == 72 &&
               offsetof(struct pectin_job_targets, height) == 76 && offsetof(struct pectin_job_targets, samples) == 80 &&
               offsetof(struct pectin_job_targets, layers) == 84 && offsetof(struct pectin_job_targets, format) == 88 &&
               offsetof(struct pectin_job_targets, zs) == 92, "pectin_job_targets");
struct pectin_pool_snapshot {
   struct mf_job_pool *(*pools)[RP_MAX_POOLS];
   bool (*busy)[RP_MAX_POOLS];
   struct mf_device *device;
   void *(*calloc)(size_t, size_t);
   bool window_server;
};
struct pectin_begin_ops {
   bool (*allocate)(void *, const struct pectin_pass *, struct pectin_begin_view *);
   const struct pectin_pending_ops *pending;
   struct pectin_pool_snapshot (*snapshot)(void *);
   struct pectin_job_targets (*targets)(void *pass);
   void (*unlock)(void);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_begin_view) == 48 && _Alignof(struct pectin_begin_view) == 8 &&
               offsetof(struct pectin_begin_view, pass) == 40 &&
               offsetof(struct pectin_begin_view, wrappers) == 0 && offsetof(struct pectin_begin_view, colors) == 16 &&
               offsetof(struct pectin_begin_view, resolves) == 24 && offsetof(struct pectin_begin_view, aspects) == 32,
               "pectin_begin_view");
_Static_assert(sizeof(struct pectin_pool_snapshot) == 40 && _Alignof(struct pectin_pool_snapshot) == 8 &&
               offsetof(struct pectin_pool_snapshot, pools) == 0 && offsetof(struct pectin_pool_snapshot, busy) == 8 &&
               offsetof(struct pectin_pool_snapshot, device) == 16 && offsetof(struct pectin_pool_snapshot, calloc) == 24 &&
               offsetof(struct pectin_pool_snapshot, window_server) == 32, "pectin_pool_snapshot");
_Static_assert(sizeof(struct pectin_begin_ops) == 48 && _Alignof(struct pectin_begin_ops) == 8 &&
               offsetof(struct pectin_begin_ops, allocate) == 0 && offsetof(struct pectin_begin_ops, pending) == 8 &&
               offsetof(struct pectin_begin_ops, snapshot) == 16 && offsetof(struct pectin_begin_ops, targets) == 24 &&
               offsetof(struct pectin_begin_ops, unlock) == 32 && offsetof(struct pectin_begin_ops, log) == 40,
               "pectin_begin_ops");
/* A successful allocation takes the lock. Rust commits or releases the
 * pass before unlocking. Only a committed pass is returned. */
struct mfrp_pass *pectin_begin_pass(bool ready, const struct mfrp_pass_desc *descriptor, void *context,
                                    const struct pectin_begin_ops *ops, char *error, size_t size);

_Static_assert(MFRP_MAX_RTS == 8 && sizeof(struct mfrp_pass_desc) == 976 && _Alignof(struct mfrp_pass_desc) == 8 &&
               offsetof(struct mfrp_pass_desc, color) == 0 && offsetof(struct mfrp_pass_desc, depth) == 768 &&
               offsetof(struct mfrp_pass_desc, stencil) == 864 && offsetof(struct mfrp_pass_desc, width) == 960 &&
               offsetof(struct mfrp_pass_desc, height) == 964 && offsetof(struct mfrp_pass_desc, samples) == 968 &&
               offsetof(struct mfrp_pass_desc, layers) == 972, "mfrp_pass_desc");

struct pectin_stencil_layout {
   uint32_t stride, padded;
   bool use_xor;
};
_Static_assert(sizeof(struct pectin_stencil_layout) == 12 && _Alignof(struct pectin_stencil_layout) == 4 &&
               offsetof(struct pectin_stencil_layout, stride) == 0 && offsetof(struct pectin_stencil_layout, padded) == 4 &&
               offsetof(struct pectin_stencil_layout, use_xor) == 8, "pectin_stencil_layout");
struct pectin_stencil_layout pectin_stencil_layout(uint32_t width, uint32_t height);

/* The completion context owns the command list and error buffer. The
 * current pass and all its targets survive every synchronous callback.
 * Copy cursor and slot requirements are in mfcs_shadow.h. Capture one
 * immutable chunk (up to 128 wrappers) before any input or writer wait.
 * A wait may retire earlier passes, never the one being recorded.
 * The pass owns eight initialized color slots and, when enabled, two
 * disjoint depth/stencil slots. Allocation uses separate scratch slots.
 * Mapped visibility blocks are synchronized before publication. Only
 * active results are touched and accumulation needs initialized bytes. */
/* Only unpublished readers expose active shadow views. The native reader
 * acquires the receipt before Rust consults the view count or the slots. */
struct rp_shadow;
struct pectin_copy_status {
   uint32_t pending;
   bool ticket, queued_compute;
};
struct pectin_copy_reader {
   void *pass;
   uint64_t receipt;
   const uint32_t *views;
   const struct rp_shadow *slots;
};
struct pectin_copy_ops {
   struct pectin_copy_status (*status)(void *pass);
   struct pectin_copy_reader (*reader)(uint32_t index);
};
struct pectin_share {
   const void *surface;
   bool writes_memory, failed;
};
struct pectin_queue {
   struct pectin_pass_job job;
   bool ticket, queued_compute;
   const struct mfrp_output *output;
   const struct mf_bo *target;
};
struct pectin_preserve {
   struct pectin_pass plan;
   uint32_t count;
   struct mf_rt_target *colors;
   struct mf_zs_target *next;
   struct mf_bo *(*scratch)[2];
};
struct pectin_colors {
   struct pectin_pass_job job;
   bool root, failed;
   const struct mf_rt_target *targets;
   uint32_t sid;
};
/* Both two-element arrays remain live through the invalidation pass.
 * Each stored non-temporary aspect has an attached BO. */
struct pectin_depth {
   const struct mf_zs_target *aspects;
   struct mf_bo *const *scratch;
};
/* The locked pass retains all 32 slots through readback. Each active
 * counter has an initialized mode, a full mapped block when present,
 * and an eight-byte result separate from the mode and GPU tables. */
struct pectin_visibility {
   const uint8_t *modes;
   struct mf_bo *const *buffers;
   uint8_t *results;
   bool add;
};
/* The recording and disjoint diagnostic span stay live through submission.
 * No job borrow may survive a split. Save the draw and buffer counts first. */
struct pectin_recording {
   void *pass;
   struct mf_job *job;
   struct mf_submit_cl *commands;
   uint64_t *gpu_us, *output;
   uint32_t *draws_done;
   uint64_t *receipt;
   bool *shared;
   uint32_t *draws;
   uint32_t reason;
   bool *post;
   uint32_t width, height;
   struct mf_bo *const *target;
   uint32_t *buffers;
   const uint32_t *job_buffers;
   const uint32_t *jobs;
   char *error;
   size_t size;
};
_Static_assert(sizeof(struct pectin_recording) == 144 && _Alignof(struct pectin_recording) == 8 &&
               offsetof(struct pectin_recording, pass) == 0 && offsetof(struct pectin_recording, job) == 8 &&
               offsetof(struct pectin_recording, commands) == 16 && offsetof(struct pectin_recording, gpu_us) == 24 &&
               offsetof(struct pectin_recording, output) == 32 && offsetof(struct pectin_recording, draws_done) == 40 &&
               offsetof(struct pectin_recording, receipt) == 48 && offsetof(struct pectin_recording, shared) == 56 &&
               offsetof(struct pectin_recording, draws) == 64 && offsetof(struct pectin_recording, reason) == 72 &&
               offsetof(struct pectin_recording, post) == 80 && offsetof(struct pectin_recording, width) == 88 &&
               offsetof(struct pectin_recording, height) == 92 && offsetof(struct pectin_recording, target) == 96 &&
               offsetof(struct pectin_recording, buffers) == 104 && offsetof(struct pectin_recording, job_buffers) == 112 &&
               offsetof(struct pectin_recording, jobs) == 120 && offsetof(struct pectin_recording, error) == 128 &&
               offsetof(struct pectin_recording, size) == 136, "pectin_recording");
struct pectin_cache_mip;
struct pectin_completion_ops {
   void (*prepare)(struct mfrp_pass *);
   void (*submit)(struct mfrp_pass *);
   struct pectin_copy_ops copies;
   struct pectin_share (*share)(void *);
   struct pectin_queue (*queue)(void *);
   const struct pectin_pending_ops *pending;
   struct pectin_recording (*recording)(void *);
   void (*publish)(void *);
   struct pectin_preserve (*preserve)(void *);
   struct pectin_job_targets (*targets)(void *pass);
   struct pectin_colors (*colors)(void *);
   struct pectin_cache_mip (*mip)(void *, uint32_t);
   struct pectin_depth (*depth)(void *);
   struct pectin_visibility (*visibility)(void *);
   void (*fail_ticket)(void *);
   uint64_t (*last_us)(void);
   uint32_t (*last_status)(void);
   void (*log)(const char *, ...);
};
_Static_assert(sizeof(struct pectin_copy_status) == 8 && _Alignof(struct pectin_copy_status) == 4 &&
               offsetof(struct pectin_copy_status, pending) == 0 && offsetof(struct pectin_copy_status, ticket) == 4 &&
               offsetof(struct pectin_copy_status, queued_compute) == 5, "pectin_copy_status");
_Static_assert(sizeof(struct pectin_copy_reader) == 32 && _Alignof(struct pectin_copy_reader) == 8 &&
               offsetof(struct pectin_copy_reader, pass) == 0 && offsetof(struct pectin_copy_reader, receipt) == 8 &&
               offsetof(struct pectin_copy_reader, views) == 16 && offsetof(struct pectin_copy_reader, slots) == 24,
               "pectin_copy_reader");
_Static_assert(sizeof(struct pectin_copy_ops) == 16 && _Alignof(struct pectin_copy_ops) == 8 &&
               offsetof(struct pectin_copy_ops, status) == 0 && offsetof(struct pectin_copy_ops, reader) == 8,
               "pectin_copy_ops");
_Static_assert(sizeof(struct pectin_share) == 16 && _Alignof(struct pectin_share) == 8 &&
               offsetof(struct pectin_share, surface) == 0 && offsetof(struct pectin_share, writes_memory) == 8 &&
               offsetof(struct pectin_share, failed) == 9,
               "pectin_share");
_Static_assert(sizeof(struct pectin_queue) == 40 && _Alignof(struct pectin_queue) == 8 &&
               offsetof(struct pectin_queue, job) == 0 && offsetof(struct pectin_queue, ticket) == 20 &&
               offsetof(struct pectin_queue, queued_compute) == 21 && offsetof(struct pectin_queue, output) == 24 &&
               offsetof(struct pectin_queue, target) == 32,
               "pectin_queue");
_Static_assert(sizeof(struct pectin_preserve) == 56 && _Alignof(struct pectin_preserve) == 8 &&
               offsetof(struct pectin_preserve, scratch) == 48 && offsetof(struct pectin_preserve, count) == 24 &&
               offsetof(struct pectin_preserve, colors) == 32 && offsetof(struct pectin_preserve, next) == 40,
               "pectin_preserve");
_Static_assert(sizeof(struct pectin_colors) == 40 && _Alignof(struct pectin_colors) == 8 &&
               offsetof(struct pectin_colors, root) == 20 &&
               offsetof(struct pectin_colors, targets) == 24 && offsetof(struct pectin_colors, sid) == 32, "pectin_colors");
_Static_assert(sizeof(struct pectin_depth) == 16 && _Alignof(struct pectin_depth) == 8 &&
               offsetof(struct pectin_depth, aspects) == 0 && offsetof(struct pectin_depth, scratch) == 8, "pectin_depth");
_Static_assert(sizeof(struct pectin_visibility) == 32 && _Alignof(struct pectin_visibility) == 8 &&
               offsetof(struct pectin_visibility, modes) == 0 && offsetof(struct pectin_visibility, buffers) == 8 &&
               offsetof(struct pectin_visibility, results) == 16 && offsetof(struct pectin_visibility, add) == 24,
               "pectin_visibility");
_Static_assert(sizeof(struct pectin_completion_ops) == 152 && _Alignof(struct pectin_completion_ops) == 8 &&
               offsetof(struct pectin_completion_ops, prepare) == 0 && offsetof(struct pectin_completion_ops, submit) == 8 &&
               offsetof(struct pectin_completion_ops, copies) == 16 &&
               offsetof(struct pectin_completion_ops, share) == 32 && offsetof(struct pectin_completion_ops, queue) == 40 &&
               offsetof(struct pectin_completion_ops, pending) == 48 && offsetof(struct pectin_completion_ops, recording) == 56 &&
               offsetof(struct pectin_completion_ops, publish) == 64 && offsetof(struct pectin_completion_ops, preserve) == 72 &&
               offsetof(struct pectin_completion_ops, targets) == 80 &&
               offsetof(struct pectin_completion_ops, colors) == 88 && offsetof(struct pectin_completion_ops, mip) == 96 &&
               offsetof(struct pectin_completion_ops, depth) == 104 &&
               offsetof(struct pectin_completion_ops, visibility) == 112 &&
               offsetof(struct pectin_completion_ops, fail_ticket) == 120 &&
               offsetof(struct pectin_completion_ops, last_us) == 128 &&
               offsetof(struct pectin_completion_ops, last_status) == 136 &&
               offsetof(struct pectin_completion_ops, log) == 144, "pectin_completion_ops");

/* Consumes the locked pass. Only pending jobs keep their storage. */
bool pectin_complete_pass(bool mip, void *context, const struct pectin_completion_ops *ops);
/* Acquire the mutex only for a live pass. Read draws before splitting,
 * since the callback can replace the active job. Unlock after publication. */
struct pectin_barrier {
   bool *failed;
   uint32_t *barriers;
   const uint32_t *draws;
   bool prepare;
};
_Static_assert(sizeof(struct pectin_barrier) == 32 && _Alignof(struct pectin_barrier) == 8 &&
               offsetof(struct pectin_barrier, failed) == 0 && offsetof(struct pectin_barrier, barriers) == 8 &&
               offsetof(struct pectin_barrier, draws) == 16 && offsetof(struct pectin_barrier, prepare) == 24,
               "render barrier");
bool pectin_complete_barrier(void *pass, void *context, const struct pectin_completion_ops *ops,
                             struct pectin_barrier (*lock)(void *), void (*unlock)(void), char *error, size_t size);

_Static_assert(sizeof(struct mf_bo) == 72 && _Alignof(struct mf_bo) == 8 &&
               offsetof(struct mf_bo, handle) == 0 && offsetof(struct mf_bo, surface_id) == 68,
               "render pass output buffer");
_Static_assert(sizeof(struct mf_surface) == 40 && _Alignof(struct mf_surface) == 8 &&
               offsetof(struct mf_surface, bo) == 0 && offsetof(struct mf_surface, offset) == 8 &&
               offsetof(struct mf_surface, width) == 12 && offsetof(struct mf_surface, height) == 16 &&
               offsetof(struct mf_surface, stride) == 20 && offsetof(struct mf_surface, tiling) == 28 &&
               MF_TILING_RASTER == 0, "render pass surface");
_Static_assert(MF_MAX_RTS == 8 && sizeof(enum mf_load_action) == 4 &&
               sizeof(struct mf_rt_target) == 128 && _Alignof(struct mf_rt_target) == 8 &&
               offsetof(struct mf_rt_target, surf) == 0 && offsetof(struct mf_rt_target, load) == 40 &&
               offsetof(struct mf_rt_target, store) == 44 && offsetof(struct mf_rt_target, clear) == 48 &&
               offsetof(struct mf_rt_target, resolve) == 80 && offsetof(struct mf_rt_target, layer_stride) == 120,
               "render pass color target");
_Static_assert(MF_FORMAT_D24S8 == 6 && MF_FORMAT_S8 == 21 &&
               sizeof(struct mf_zs_target) == 48 && _Alignof(struct mf_zs_target) == 8 &&
               offsetof(struct mf_zs_target, surf) == 0 && offsetof(struct mf_zs_target, layer_stride) == 40 &&
               offsetof(struct mf_zs_target, load) == 44 && offsetof(struct mf_zs_target, store) == 45,
               "render pass depth/stencil target");

_Static_assert(sizeof(enum mf_format) == 4 && MF_MAX_LAYERS == 256 && MFCS_MAX_LEVELS == 15, "pass limits");
_Static_assert(MFCS_TEX_2D == 0 && MFCS_TEX_3D == 4 && MFCS_TEX_2D_MS == 6, "texture types");
_Static_assert(MF_LOAD_DONT_CARE == 0 && MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2, "load actions");
_Static_assert(sizeof(struct pectin_pass) == 24 && _Alignof(struct pectin_pass) == 4 &&
               offsetof(struct pectin_pass, width) == 0 && offsetof(struct pectin_pass, height) == 4 &&
               offsetof(struct pectin_pass, samples) == 8 && offsetof(struct pectin_pass, layers) == 12 &&
               offsetof(struct pectin_pass, zs_format) == 16 && offsetof(struct pectin_pass, has_depth) == 17 &&
               offsetof(struct pectin_pass, has_stencil) == 18 && offsetof(struct pectin_pass, zs_on) == 19 &&
               offsetof(struct pectin_pass, status) == 20,
               "pectin_pass");
_Static_assert(sizeof(struct mfrp_attachment) == 96 && _Alignof(struct mfrp_attachment) == 8 &&
               offsetof(struct mfrp_attachment, pixel_format) == 0 && offsetof(struct mfrp_attachment, handle) == 4 &&
               offsetof(struct mfrp_attachment, va) == 8 && offsetof(struct mfrp_attachment, offset) == 12 &&
               offsetof(struct mfrp_attachment, width) == 16 && offsetof(struct mfrp_attachment, height) == 20 &&
               offsetof(struct mfrp_attachment, pitch) == 24 && offsetof(struct mfrp_attachment, load) == 28 &&
               offsetof(struct mfrp_attachment, store) == 29 && offsetof(struct mfrp_attachment, resolve_handle) == 32 &&
               offsetof(struct mfrp_attachment, resolve_va) == 36 &&
               offsetof(struct mfrp_attachment, resolve_offset) == 40 &&
               offsetof(struct mfrp_attachment, resolve_pitch) == 44 && offsetof(struct mfrp_attachment, resolve) == 48 &&
               offsetof(struct mfrp_attachment, resolve_gpu_clean) == 49 &&
               offsetof(struct mfrp_attachment, resolve_no_post_sync) == 50 &&
               offsetof(struct mfrp_attachment, clear) == 56 && offsetof(struct mfrp_attachment, gpu_clean) == 88 &&
               offsetof(struct mfrp_attachment, no_post_sync) == 89 &&
               offsetof(struct mfrp_attachment, layer_stride) == 92,
               "mfrp_attachment");
_Static_assert(sizeof(struct mfcs_texture) == 184 && _Alignof(struct mfcs_texture) == 8 &&
               offsetof(struct mfcs_texture, handle) == 0 && offsetof(struct mfcs_texture, va) == 4 &&
               offsetof(struct mfcs_texture, offset) == 8 && offsetof(struct mfcs_texture, width) == 12 &&
               offsetof(struct mfcs_texture, height) == 16 && offsetof(struct mfcs_texture, pitch) == 20 &&
               offsetof(struct mfcs_texture, pixel_format) == 24 && offsetof(struct mfcs_texture, swizzle) == 28 &&
               offsetof(struct mfcs_texture, kind) == 32 && offsetof(struct mfcs_texture, layers) == 36 &&
               offsetof(struct mfcs_texture, levels) == 40 && offsetof(struct mfcs_texture, level_offset) == 44 &&
               offsetof(struct mfcs_texture, level_pitch) == 104 && offsetof(struct mfcs_texture, gen) == 168 &&
               offsetof(struct mfcs_texture, gpu_clean) == 176 && offsetof(struct mfcs_texture, no_post_sync) == 177 &&
               offsetof(struct mfcs_texture, owned_bo) == 178 && offsetof(struct mfcs_texture, surface_id) == 180,
               "mfcs_texture");

#endif
