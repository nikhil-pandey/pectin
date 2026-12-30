/* Private layout decisions for Metal passes. The caller owns the buffers. */
#ifndef PECTIN_MFCS_PASS_H
#define PECTIN_MFCS_PASS_H

#include "mfcs.h"
#include "mfv3d.h"

enum {
   PECTIN_BIND_READY, PECTIN_BIND_UNSUPPORTED, PECTIN_BIND_COMPRESSED, PECTIN_BIND_SUBSAMPLED,
   PECTIN_BIND_ALIGNMENT, PECTIN_BIND_MIP, PECTIN_BIND_KIND, PECTIN_BIND_SWIZZLE,
   PECTIN_BIND_UNBOUND_TEXTURE, PECTIN_BIND_UNBOUND_SAMPLER,
};
struct pectin_metal_texture_key {
   uint8_t status, level, expected, format;
   uint32_t swizzle;
};
_Static_assert(sizeof(struct pectin_metal_texture_key) == 8 && _Alignof(struct pectin_metal_texture_key) == 4 &&
               offsetof(struct pectin_metal_texture_key, status) == 0 && offsetof(struct pectin_metal_texture_key, level) == 1 &&
               offsetof(struct pectin_metal_texture_key, expected) == 2 && offsetof(struct pectin_metal_texture_key, format) == 3 &&
               offsetof(struct pectin_metal_texture_key, swizzle) == 4, "pectin_metal_texture_key");
/* The texture comparison supplies one initialized bound texture. */
struct pectin_metal_texture_key pectin_metal_texture_key(const struct mfcs_texture *texture, uint8_t dimension,
                                             bool render, bool read, bool write);

/* Byte-count query for the parameter comparison archive. */
uint32_t pectin_render_param_bytes(uint32_t mip_used);

/* Synchronous under the compiler lock. Keep the pass, client data and
 * 96-entry UBO table live. Only masked slots are visited. For client
 * buffers the wrapper checks ownership before permitting shared reads.
 * Bound textures supply their complete descriptors for span calculation. */
enum { RP_UBO_UPLOAD, RP_UBO_BUFFER, RP_UBO_ALLOCATE_ZERO, RP_UBO_ZERO, RP_UBO_TEXTURE };
enum { RP_UBO_READY, RP_UBO_UPLOAD_FAILED, RP_UBO_WRAP_FAILED };
struct pectin_ubo {
   uint8_t source, slot, index;
   bool binning, no_sync, shared_read;
};
_Static_assert(sizeof(struct pectin_ubo) == 6 && _Alignof(struct pectin_ubo) == 1 &&
               offsetof(struct pectin_ubo, source) == 0 && offsetof(struct pectin_ubo, slot) == 1 &&
               offsetof(struct pectin_ubo, index) == 2 && offsetof(struct pectin_ubo, binning) == 3 &&
               offsetof(struct pectin_ubo, no_sync) == 4 && offsetof(struct pectin_ubo, shared_read) == 5,
               "pectin_ubo");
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
struct pectin_capacity {
   uint32_t buffers, shadows;
   bool transient_depth, transient_stencil;
};
struct pectin_pass_room {
   uint32_t indirect;
   bool resources_full;
};
_Static_assert(sizeof(struct pectin_capacity) == 12 && _Alignof(struct pectin_capacity) == 4 &&
               offsetof(struct pectin_capacity, buffers) == 0 && offsetof(struct pectin_capacity, shadows) == 4 &&
               offsetof(struct pectin_capacity, transient_depth) == 8 &&
               offsetof(struct pectin_capacity, transient_stencil) == 9, "pectin_capacity");
_Static_assert(sizeof(struct pectin_pass_room) == 8 && _Alignof(struct pectin_pass_room) == 4 &&
               offsetof(struct pectin_pass_room, indirect) == 0 && offsetof(struct pectin_pass_room, resources_full) == 4,
               "pectin_pass_room");
/* Individual draw limits for the pass comparison. */
struct pectin_pass_room pectin_pass_draw_room(struct pectin_capacity, uint32_t layers);
bool pectin_can_bound(struct pectin_pass_job, uint32_t draws, uint32_t width, uint32_t height, bool bbox_only);
/* Used by the pass and source-inclusion coverage fixtures. */
bool pectin_partial_clip(uint32_t width, uint32_t height, uint32_t x0, uint32_t y0, uint32_t x1, uint32_t y1);
struct pectin_bound_draw {
   float viewport[4];
   uint32_t width, height, vertices, stride, instances;
   uint8_t primitive, index_type;
   bool offset;
};
_Static_assert(sizeof(struct pectin_bound_draw) == 40 && _Alignof(struct pectin_bound_draw) == 4 &&
               offsetof(struct pectin_bound_draw, viewport) == 0 && offsetof(struct pectin_bound_draw, width) == 16 &&
               offsetof(struct pectin_bound_draw, height) == 20 && offsetof(struct pectin_bound_draw, vertices) == 24 &&
               offsetof(struct pectin_bound_draw, stride) == 28 && offsetof(struct pectin_bound_draw, instances) == 32 &&
               offsetof(struct pectin_bound_draw, primitive) == 36 && offsetof(struct pectin_bound_draw, index_type) == 37 &&
               offsetof(struct pectin_bound_draw, offset) == 38, "pectin_bound_draw");
bool pectin_fixed_draw(struct pectin_bound_draw);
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
struct pectin_pass_store {
   struct pectin_pass_job job;
   uint32_t handle, offset, stride, width, height, pass_width, pass_height;
   uint32_t output_handle, output_pitch, output_width, output_height;
   bool store, load, resolve, raster;
};
enum {
   RP_FLUSH_EARLIER, RP_WAIT_INPUTS, RP_MARK, RP_INVALIDATE, RP_CAN_QUEUE, RP_MAKE_ROOM,
   RP_JOIN, RP_TRACK_SHARED, RP_SUBMIT_ASYNC, RP_SUBMIT_SYNC, RP_FINISH_COPIES,
};

_Static_assert(sizeof(struct pectin_pass_job) == 20 && _Alignof(struct pectin_pass_job) == 4 &&
               offsetof(struct pectin_pass_job, targets) == 0 && offsetof(struct pectin_pass_job, samples) == 4 &&
               offsetof(struct pectin_pass_job, layers) == 8 && offsetof(struct pectin_pass_job, jobs) == 12 &&
               offsetof(struct pectin_pass_job, depth_stencil) == 16, "pectin_pass_job");
_Static_assert(sizeof(struct pectin_pass_store) == 68 && _Alignof(struct pectin_pass_store) == 4 &&
               offsetof(struct pectin_pass_store, job) == 0 &&
               offsetof(struct pectin_pass_store, handle) == 20 &&
               offsetof(struct pectin_pass_store, offset) == 24 &&
               offsetof(struct pectin_pass_store, stride) == 28 &&
               offsetof(struct pectin_pass_store, width) == 32 &&
               offsetof(struct pectin_pass_store, height) == 36 &&
               offsetof(struct pectin_pass_store, pass_width) == 40 &&
               offsetof(struct pectin_pass_store, pass_height) == 44 &&
               offsetof(struct pectin_pass_store, output_handle) == 48 &&
               offsetof(struct pectin_pass_store, output_pitch) == 52 &&
               offsetof(struct pectin_pass_store, output_width) == 56 &&
               offsetof(struct pectin_pass_store, output_height) == 60 &&
               offsetof(struct pectin_pass_store, store) == 64 &&
               offsetof(struct pectin_pass_store, load) == 65 &&
               offsetof(struct pectin_pass_store, resolve) == 66 &&
               offsetof(struct pectin_pass_store, raster) == 67, "pectin_pass_store");

/* Synchronous steps under the compiler lock. Keep the native context and
 * pass alive through the call. Mirror preparation and mip storage require
 * the corresponding callback and root texture, respectively. */
enum {
   RP_PRESERVE_TARGETS, RP_DRAIN, RP_PREPARE_MIRRORS, RP_COPY_SHADOWS, RP_TRY_SHARE, RP_ENCODE,
   RP_SUBMIT, RP_VISIBILITY, RP_RECORD_SPLIT, RP_INVALIDATE_COLORS, RP_INVALIDATE_DEPTH_STENCIL,
   RP_RELEASE_SHADOWS, RP_RESTART, RP_PUBLISH_TIME, RP_CACHE_COLORS, RP_RECORD_FINAL, RP_RECORD_FAILURE,
};
enum { RP_BARRIER_FAILED, RP_BARRIER_EMPTY, RP_BARRIER_SPLIT, RP_BARRIER_REJECTED };
#define RP_MAX_POOLS 16
struct pectin_pools {
   uint16_t allocated, compact, busy;
};
struct pectin_access {
   uint32_t handle, offset, surface_id;
   bool shared_read;
};
_Static_assert(sizeof(struct pectin_pools) == 6 && _Alignof(struct pectin_pools) == 2 &&
               offsetof(struct pectin_pools, allocated) == 0 && offsetof(struct pectin_pools, compact) == 2 &&
               offsetof(struct pectin_pools, busy) == 4, "pectin_pools");
_Static_assert(sizeof(struct pectin_access) == 16 && _Alignof(struct pectin_access) == 4 &&
               offsetof(struct pectin_access, handle) == 0 && offsetof(struct pectin_access, offset) == 4 &&
               offsetof(struct pectin_access, surface_id) == 8 && offsetof(struct pectin_access, shared_read) == 12,
               "pectin_access");
_Static_assert(sizeof(struct mf_bo) == 72 && _Alignof(struct mf_bo) == 8 &&
               offsetof(struct mf_bo, handle) == 0 && offsetof(struct mf_bo, offset) == 4 &&
               offsetof(struct mf_bo, size) == 8 && offsetof(struct mf_bo, map) == 16 && offsetof(struct mf_bo, no_sync) == 24 &&
               offsetof(struct mf_bo, no_post_sync) == 25 && offsetof(struct mf_bo, shared_read) == 27 &&
               offsetof(struct mf_bo, binning) == 28 && offsetof(struct mf_bo, surface_id) == 68,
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
/* The compiler lock protects the client slot. Only comparison workloads
 * substitute their own IOKit operations, keeping the native prototypes. */
struct mf_iokit;
struct pectin_queue_hooks {
   bool (*wait)(struct mf_iokit *, uint64_t);
   bool (*writer)(struct mf_iokit *, uint32_t);
   void (*note)(uint32_t, uint64_t);
   uint64_t (*transfer)(struct mf_iokit *, const struct mf_submit_tfu *);
   uint64_t (*submit)(struct mf_iokit *, const struct mf_submit_cl *, bool *);
   bool (*finish)(struct mf_iokit *, const struct mf_submit_cl *, uint64_t, bool);
};
struct pectin_render_queue {
   struct mf_device *device;
   struct mf_iokit *const *client;
   const struct pectin_queue_hooks *hooks;
};
struct pectin_submission {
   const struct mf_submit_cl *commands;
   bool post;
};
_Static_assert(sizeof(struct pectin_queue_hooks) == 48 && _Alignof(struct pectin_queue_hooks) == 8 &&
               offsetof(struct pectin_queue_hooks, wait) == 0 && offsetof(struct pectin_queue_hooks, writer) == 8 &&
               offsetof(struct pectin_queue_hooks, note) == 16 && offsetof(struct pectin_queue_hooks, transfer) == 24 &&
               offsetof(struct pectin_queue_hooks, submit) == 32 && offsetof(struct pectin_queue_hooks, finish) == 40,
               "pectin_queue_hooks");
_Static_assert(sizeof(struct pectin_render_queue) == 24 && _Alignof(struct pectin_render_queue) == 8 &&
               offsetof(struct pectin_render_queue, device) == 0 && offsetof(struct pectin_render_queue, client) == 8 &&
               offsetof(struct pectin_render_queue, hooks) == 16, "pectin_render_queue");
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
#ifdef PECTIN_COMPILER_COMPARISON
_Static_assert(offsetof(struct mfrp_output, mark) == 24, "fixture mark");
#else
_Static_assert(offsetof(struct mfrp_output, damage) == 24, "damage sink");
#endif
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

struct pectin_input_wait {
   struct pectin_access access;
   bool writer;
};
_Static_assert(sizeof(struct pectin_input_wait) == 20 && _Alignof(struct pectin_input_wait) == 4 &&
               offsetof(struct pectin_input_wait, access) == 0 && offsetof(struct pectin_input_wait, writer) == 16,
               "input wait");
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
#ifdef PECTIN_COMPILER_COMPARISON
struct pectin_counter {
   uint32_t buffer, offset; /* UINT32_MAX buffer for an invalid result slot */
};
_Static_assert(sizeof(struct pectin_counter) == 8 && _Alignof(struct pectin_counter) == 4 &&
               offsetof(struct pectin_counter, buffer) == 0 && offsetof(struct pectin_counter, offset) == 4,
               "pectin_counter");
struct pectin_counter pectin_pass_counter(uint32_t offset, size_t size);
#endif
struct pectin_pass_formats {
   uint32_t (*cpp)(enum mf_format);
   bool (*resolvable)(enum mf_format);
   uint32_t (*uif_size)(uint32_t width, uint32_t height, enum mf_format);
};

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

struct pectin_pass_target {
   uint32_t bytes, offset, width, height, pitch, layer_stride;
   uint8_t format, load;
   bool store;
   uint8_t status;
};

struct pectin_pass_diagnostic {
   char text[192];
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

#ifdef PECTIN_COMPILER_COMPARISON
bool pectin_aspect_store(bool store, bool bound, bool scratch);
struct pectin_pass_diagnostic pectin_color_store(uint32_t index, bool bound, bool resolve, bool destination);
#endif

/* Supply status, slot and mip level from the same stage key. Keep slot storage
 * aligned and immutable until the diagnostic returns. Unbound
 * textures and missing samplers need only addressable slot storage. */
struct pectin_pass_diagnostic pectin_binding_diagnostic(uint8_t status, uint8_t slot, uint8_t expected,
                                                        uint8_t level, bool render,
                                                        const struct mfcs_texture *texture);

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

uint32_t pectin_pass_texture_span(const struct mfcs_texture *texture);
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
#ifdef PECTIN_COMPILER_COMPARISON
   bool callback;
#endif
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
#ifdef PECTIN_COMPILER_COMPARISON
   bool (*submit)(void *, uint8_t);
#else
   void (*submit)(struct mfrp_pass *);
#endif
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
#ifdef PECTIN_COMPILER_COMPARISON
_Static_assert(offsetof(struct pectin_share, callback) == 10, "pectin_share fixture callback");
#endif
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

#ifdef PECTIN_COMPILER_COMPARISON
struct mf_bo *pectin_test_wrap(struct pectin_wrappers, struct pectin_access, uint32_t size, bool no_sync,
                               bool no_post_sync);
struct mf_bo *pectin_test_wrap_buffer(struct pectin_wrappers, const struct mfcs_buffer *, bool read_only);
bool pectin_test_copy_shadows(void *context, const struct pectin_completion_ops *ops);
bool pectin_test_submit_render(void *context, const struct pectin_completion_ops *ops);
bool pectin_test_split(bool prepare, void *context, const struct pectin_completion_ops *ops);
#endif

/* Individual decisions and callback scripts in the pass comparison. */
enum { RP_BEGIN_COLOR, RP_BEGIN_RESOLVE, RP_BEGIN_DEPTH, RP_BEGIN_STENCIL };
bool pectin_compact_job(struct pectin_pass_job, bool window_server, bool disabled);
uint32_t pectin_pick_pool(struct pectin_pools pools, bool compact, uint32_t limit);
uint32_t pectin_merge_binding(struct pectin_access access, struct mf_bo *wrappers, uint32_t count,
                              uint32_t size, bool no_sync, bool no_post_sync);

/* Returns the resolved render receipt, or MF_PART_FAILED if none was published. */
uint64_t pectin_retire_pass(void *pass, pectin_retire_step perform);
bool pectin_complete_copies(uint64_t receipts[MFCS_MAX_LEVELS], uint32_t levels, uint32_t handle,
                             bool (*wait)(uint64_t), void (*invalidate)(uint32_t, uint32_t));

/* Query the locked queue by index. No query overlaps retirement. A wait
 * on an input chunk can retire earlier passes, never the chunk's owner. */
typedef bool (*pectin_pass_conflicts)(uint32_t index, struct pectin_access access);
void pectin_wait_storage(struct pectin_access access, uint32_t pending, uint32_t (*output)(uint32_t),
                         pectin_pass_conflicts conflicts, void (*retire)(void));
bool pectin_resource_idle(uint32_t handle, uint32_t pending, pectin_pass_conflicts conflicts);
bool pectin_partial_store(struct pectin_pass_store);
uint32_t pectin_in_flight_limit(bool window_server);
bool pectin_conflicts(struct pectin_access access, const struct mf_bo *wrappers, uint32_t count);

bool pectin_keep_mip(struct pectin_pass_job, bool root, bool failed, bool resolve);
/* Bit zero is depth, bit one is stencil. */
uint8_t pectin_split_aspects(bool depth, bool stencil, bool packed);
uint8_t pectin_invalidate_aspects(uint8_t store, uint8_t scratch, bool same);

bool pectin_job_can_queue(struct pectin_pass_job, bool queued, bool tracked, uint32_t sid, uint32_t handle,
                          uint32_t target_sid, uint32_t target_handle);
bool pectin_submit_pass(bool share, void *context, bool (*perform)(void *, uint8_t));
bool pectin_split_pass(bool prepare, void *context, bool (*perform)(void *, uint8_t));
uint8_t pectin_pass_barrier(bool failed, uint32_t draws, bool prepare, void *context,
                            bool (*perform)(void *, uint8_t));
bool pectin_finish_pass(bool mip, void *context, bool (*perform)(void *, uint8_t));

uint32_t pectin_input_waits(const struct mf_bo *wrappers, uint32_t count, struct pectin_input_wait *waits);

/* One fully initialized and synchronized BO. Only active result slots are
 * accessed. Their previous bytes must be initialized when adding. */
void pectin_pass_visibility(const uint8_t modes[RP_BO_COUNTERS], const uint8_t gpu[RP_COUNTER_BYTES],
                            uint8_t *results, bool add);

/* Standalone comparisons only. Supply synthetic format queries and
 * unmodified pass plans. Keep all inputs immutable and live through the call. */
typedef uint32_t (*pectin_layout_pitch)(const struct mfcs_texture *);
void pectin_test_compute_params(uint32_t words[1128], const uint32_t grid[3], uint32_t width, uint32_t height,
                           uint32_t used, const struct mfcs_texture textures[16], pectin_layout_pitch pitch);
void pectin_test_render_params(uint32_t *words, int32_t base_vertex, uint32_t mip_used,
                          const struct mfcs_texture vertex[16], const struct mfcs_texture fragment[16],
                          pectin_layout_pitch pitch);

struct pectin_pass_diagnostic pectin_test_begin_pass(
   const struct pectin_pass_formats *formats, const struct mfrp_pass_desc *descriptor, void *context,
   bool (*allocate)(void *, const struct pectin_pass *),
   bool (*bind)(void *, uint8_t, uint32_t, const struct mfrp_attachment *, const struct pectin_pass_target *),
   bool (*pool)(void *, uint32_t), bool (*retire)(void *), bool (*start)(void *, bool));
struct pectin_pass_diagnostic pectin_pass_diagnostic(const struct pectin_pass_target *target,
                                                       const struct mfrp_attachment *attachment, uint32_t index);
struct pectin_pass pectin_pass_plan(uint32_t width, uint32_t height, uint32_t samples, uint32_t layers,
                                     uint32_t depth, uint32_t stencil);
struct pectin_pass_target pectin_pass_color(const struct pectin_pass_formats *formats,
                                             const struct pectin_pass *pass,
                                             const struct mfrp_attachment *attachment, uint32_t index);
struct pectin_pass_target pectin_pass_resolve(const struct pectin_pass_formats *formats,
                                               const struct pectin_pass *pass,
                                               const struct mfrp_attachment *attachment, uint8_t format);
struct pectin_pass_target pectin_pass_depth_stencil(const struct pectin_pass_formats *formats,
                                                     const struct pectin_pass *pass,
                                                     const struct mfrp_attachment *attachment, bool stencil);
uint32_t pectin_test_pass_pitch(const struct pectin_pass_formats *formats, uint32_t width, uint32_t height, bool combined);
struct pectin_pass_target pectin_pass_scratch(const struct pectin_pass_formats *formats, uint32_t width,
                                               uint32_t height, uint32_t samples, uint32_t layers, uint8_t format);
uint32_t pectin_test_texture_span(const struct mfcs_texture *texture, uint32_t block_height);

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

_Static_assert(sizeof(struct pectin_pass_diagnostic) == 192 && _Alignof(struct pectin_pass_diagnostic) == 1 &&
               offsetof(struct pectin_pass_diagnostic, text) == 0, "pass diagnostic");
_Static_assert(sizeof(enum mf_format) == 4 && MF_MAX_LAYERS == 256 && MFCS_MAX_LEVELS == 15, "pass limits");
_Static_assert(MFCS_TEX_2D == 0 && MFCS_TEX_3D == 4 && MFCS_TEX_2D_MS == 6, "texture types");
_Static_assert(MF_LOAD_DONT_CARE == 0 && MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2, "load actions");
_Static_assert(sizeof(struct pectin_pass_formats) == 24 && _Alignof(struct pectin_pass_formats) == 8 &&
               offsetof(struct pectin_pass_formats, cpp) == 0 && offsetof(struct pectin_pass_formats, resolvable) == 8 &&
               offsetof(struct pectin_pass_formats, uif_size) == 16,
               "pectin_pass_formats");
_Static_assert(sizeof(struct pectin_pass) == 24 && _Alignof(struct pectin_pass) == 4 &&
               offsetof(struct pectin_pass, width) == 0 && offsetof(struct pectin_pass, height) == 4 &&
               offsetof(struct pectin_pass, samples) == 8 && offsetof(struct pectin_pass, layers) == 12 &&
               offsetof(struct pectin_pass, zs_format) == 16 && offsetof(struct pectin_pass, has_depth) == 17 &&
               offsetof(struct pectin_pass, has_stencil) == 18 && offsetof(struct pectin_pass, zs_on) == 19 &&
               offsetof(struct pectin_pass, status) == 20,
               "pectin_pass");
_Static_assert(sizeof(struct pectin_pass_target) == 28 && _Alignof(struct pectin_pass_target) == 4 &&
               offsetof(struct pectin_pass_target, bytes) == 0 && offsetof(struct pectin_pass_target, offset) == 4 &&
               offsetof(struct pectin_pass_target, width) == 8 && offsetof(struct pectin_pass_target, height) == 12 &&
               offsetof(struct pectin_pass_target, pitch) == 16 &&
               offsetof(struct pectin_pass_target, layer_stride) == 20 &&
               offsetof(struct pectin_pass_target, format) == 24 && offsetof(struct pectin_pass_target, load) == 25 &&
               offsetof(struct pectin_pass_target, store) == 26 && offsetof(struct pectin_pass_target, status) == 27,
               "pectin_pass_target");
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
