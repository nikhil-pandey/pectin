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
_Static_assert(sizeof(struct mf_bo) == 72 && _Alignof(struct mf_bo) == 8 &&
               offsetof(struct mf_bo, handle) == 0 && offsetof(struct mf_bo, offset) == 4 &&
               offsetof(struct mf_bo, size) == 8 && offsetof(struct mf_bo, map) == 16 && offsetof(struct mf_bo, no_sync) == 24 &&
               offsetof(struct mf_bo, no_post_sync) == 25 && offsetof(struct mf_bo, shared_read) == 27 &&
               offsetof(struct mf_bo, binning) == 28 && offsetof(struct mf_bo, upload_bytes) == 32 &&
               offsetof(struct mf_bo, name) == 36 && offsetof(struct mf_bo, surface_id) == 68,
               "render buffer wrapper");
/* A pass lends a stationary head slot. Rust owns the list of BO chunks. */
struct rp_chunk;
struct pectin_wrappers {
   struct rp_chunk **head;
};
_Static_assert(sizeof(struct pectin_wrappers) == 8 && _Alignof(struct pectin_wrappers) == 8 &&
               offsetof(struct pectin_wrappers, head) == 0, "pectin_wrappers");

/* While holding the compiler lock, scan the original queue before
 * retiring any pass. Each render ticket stays live through release of
 * its last outstanding reference. Only the count is read unlocked. */
_Static_assert(sizeof(struct mfrp_ticket) == 12 && _Alignof(struct mfrp_ticket) == 4 &&
               offsetof(struct mfrp_ticket, outstanding) == 0 && offsetof(struct mfrp_ticket, failed) == 4 &&
               offsetof(struct mfrp_ticket, fault) == 8, "render ticket");
_Static_assert(sizeof(_Atomic unsigned) == 4 && _Alignof(_Atomic unsigned) == 4, "render queue count");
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
_Static_assert(sizeof(struct pectin_render_queue) == 16 && _Alignof(struct pectin_render_queue) == 8 &&
               offsetof(struct pectin_render_queue, device) == 0 && offsetof(struct pectin_render_queue, client) == 8,
               "pectin_render_queue");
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
   _Atomic unsigned *count;
   bool (*server)(void);
   struct mfrp_pass *(*slots)[RP_MAX_POOLS - 1];
   struct pectin_chunk (*chunk)(void *, const void *previous, bool waits);
   const struct pectin_pass_storage *storage;
   const struct pectin_render_queue *queue;
   struct pectin_cache_targets (*targets)(void *);
   struct pectin_damage (*damage)(void *);
   bool diagnostics;
};
_Static_assert(sizeof(struct pectin_chunk) == 24 && offsetof(struct pectin_chunk, bindings) == 8 &&
               offsetof(struct pectin_chunk, count) == 16, "pectin_chunk");
_Static_assert(sizeof(struct pectin_pending_ops) == 72 && _Alignof(struct pectin_pending_ops) == 8 &&
               offsetof(struct pectin_pending_ops, count) == 0 && offsetof(struct pectin_pending_ops, server) == 8 &&
               offsetof(struct pectin_pending_ops, slots) == 16 && offsetof(struct pectin_pending_ops, chunk) == 24 &&
               offsetof(struct pectin_pending_ops, storage) == 32 && offsetof(struct pectin_pending_ops, queue) == 40 &&
               offsetof(struct pectin_pending_ops, targets) == 48 && offsetof(struct pectin_pending_ops, damage) == 56 &&
               offsetof(struct pectin_pending_ops, diagnostics) == 64, "pectin_pending_ops");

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

_Static_assert(sizeof(struct mf_submit_cl) == 568 && _Alignof(struct mf_submit_cl) == 8, "render submission");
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
