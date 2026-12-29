/* WindowServer surface wrappers and CPU upload storage, under g_lock. */
#ifndef PECTIN_STORAGE_H
#define PECTIN_STORAGE_H
#include "batch.h"
#include "rings.h"
#include "upload.h"
#include "mfv3d.h"

struct pectin_client {
   uint32_t handle, va, size, surface_id;
   uint64_t generation;
   bool clean, no_post_sync;
};
struct pectin_raster_storage {
   uint32_t format, alpha_offset;
   bool separate_alpha, twin;
};
struct pectin_foreign {
   struct mf_bo buffers[40];
   uint64_t generations[40];
   uint32_t count;
};
struct pectin_source {
   struct pectin_image image;
   uint32_t pitch, alpha_pitch;
   uintptr_t cpu, alpha_cpu;
};
struct pectin_binding {
   struct mf_bo *bo;
   uint32_t offset, pitch, alpha_offset, alpha_pitch;
};
struct pectin_snapshot { struct pectin_source source; struct pectin_binding binding; };
enum { PECTIN_STAGE_INVALID, PECTIN_STAGE_RING, PECTIN_STAGE_CACHE, PECTIN_STAGE_CONFLICT };
struct pectin_stage_plan { uint32_t kind, bytes, pitch, alpha_offset, alpha_pitch; };
enum { PECTIN_POOL_NONE, PECTIN_POOL_COMPACT, PECTIN_POOL_SMALL, PECTIN_POOL_LARGE, PECTIN_POOL_BIG };
struct pectin_storage { uint32_t pool, offset, allocate; };
struct pectin_large_pool {
   struct mf_bo *buffers[8], *slots[24];
   uint32_t owners[8], next;
};

/* The pool belongs to the locked compositor. Operations run synchronously
 * and cannot reenter the pool. A wait can change the queue and recordings.
 * For large buffer reuse, waits and client must point to the locked
 * flight operations and live backend field. Only cache allocations
 * require a valid mapping at creation. */
struct pectin_upload_pool {
   struct pectin_large_pool large;
   struct mf_bo *small[24];
   bool attempted[24];
   struct mf_bo *cache;
   uint32_t capacity;
   struct mf_bo *compact[24];
};
struct pectin_upload_ops {
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct mf_bo *(*create)(uint32_t bytes, const char *name, const char *label, bool cache);
   void (*destroy)(struct mf_bo *);
#else
   struct mf_device *device;
   void (*log)(uint32_t bytes, const char *label, bool cached);
#endif
};

/* Pointers from the current draw only. Cached source addresses are identity
 * keys and cannot be used to access a previous client's storage. */
struct pectin_upload_data {
   struct pectin_image image;
   uint32_t pitch, second_pitch;
   const void *pixels, *second;
};
struct mf_iokit;
#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_same_upload(struct pectin_binding, struct pectin_upload_data);
/* Supply the owning IOKit client for cache synchronization, NULL for other backends. */
bool pectin_copy_upload(struct pectin_binding, struct pectin_upload_data, bool cache, struct mf_iokit *);
#endif

#ifndef PECTIN_COMPOSITOR_COMPARISON
/* The slot and compact banks each have NSUB entries. Rust reads the
 * active index at each use, including after replay or a resource wait. */
struct sub_slot;
struct pectin_stream_storage {
   const int *current;
   struct sub_slot *slots;
   struct mf_bo **compact;
};
_Static_assert(sizeof(struct pectin_stream_storage) == 24 && _Alignof(struct pectin_stream_storage) == 8 &&
               offsetof(struct pectin_stream_storage, current) == 0 && offsetof(struct pectin_stream_storage, slots) == 8 &&
               offsetof(struct pectin_stream_storage, compact) == 16, "stream storage");
#endif
struct pectin_stream_buffers { struct mf_bo *compact, *vertex, *params; };
struct pectin_selected { struct mf_bo *vertex, *params; uint32_t param_offset; };
_Static_assert(sizeof(struct pectin_selected) == 24 && _Alignof(struct pectin_selected) == 8 &&
               offsetof(struct pectin_selected, vertex) == 0 && offsetof(struct pectin_selected, params) == 8 &&
               offsetof(struct pectin_selected, param_offset) == 16, "selected streams");
_Static_assert(MF_MAX_JOB_BOS == 64, "job BO capacity");

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct mf_bo pectin_wrap_target(struct pectin_client, bool twin);
#endif
struct pectin_selected pectin_select_streams(struct pectin_stream_buffers, struct pectin_usage,
                                              uint32_t vertex_bytes, uint32_t param_bytes);
bool pectin_draw_fits(struct mf_bo *const *bos, uint32_t count, struct pectin_usage,
                      uint32_t vertex_bytes, uint32_t param_bytes, struct pectin_stream_buffers);
bool pectin_drain_cache(bool miss, bool active, const bool readers[24]);
struct pectin_raster_storage pectin_raster_storage(int fmt, uint32_t offset, uint32_t alpha);
uint32_t pectin_wrap_source(struct pectin_foreign *, struct pectin_client);
void pectin_record_sources(const struct pectin_foreign *, struct pectin_history *, uint32_t target);
uint32_t pectin_find_upload(const struct pectin_snapshot *, uint32_t count, const struct pectin_source *);
struct pectin_stage_plan pectin_stage_plan(struct pectin_image, bool have_big);
struct pectin_storage pectin_stage_storage(struct pectin_stage_plan, struct pectin_usage, bool pack_small,
                                           uint32_t capacity);
uint32_t pectin_large_wait(const struct pectin_large_pool *);
void pectin_bind_large(struct pectin_large_pool *, uint32_t slot);

#ifdef PECTIN_COMPOSITOR_COMPARISON
static inline struct pectin_client
target_storage(const struct mfws_surface *s)
{
   return (struct pectin_client){
      .handle = s->handle, .va = s->va, .size = s->len,
      .clean = s->gpu_clean != 0, .no_post_sync = s->no_post_sync != 0,
   };
}
#endif

static inline struct pectin_upload_data
upload_data(const struct mfws_surface *s, int fmt)
{
   const void *second = mfws_fmt_has_plane1(fmt) ? s->alpha_cpu : NULL;
   return (struct pectin_upload_data){upload_image(s, fmt), s->pitch, second ? s->alpha_pitch : 0, s->cpu, second};
}

static inline struct pectin_source
upload_source(const struct mfws_surface *s, int fmt)
{
   const bool second = mfws_fmt_has_plane1(fmt);
   return (struct pectin_source){
      .image = upload_image(s, fmt), .pitch = s->pitch, .cpu = (uintptr_t)s->cpu,
      .alpha_pitch = second ? s->alpha_pitch : 0, .alpha_cpu = second ? (uintptr_t)s->alpha_cpu : 0,
   };
}

_Static_assert(MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_RGBA8_UNORM == 1 && MF_FORMAT_R32_UINT == 2 &&
               MF_FORMAT_RGBA16F == 3 && MF_FORMAT_BGR10A2_UNORM == 20, "raster formats");
#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(mf_bo, 72, 8);
CHECK_FIELD(mf_bo, handle, 0);
CHECK_FIELD(mf_bo, offset, 4);
CHECK_FIELD(mf_bo, size, 8);
CHECK_FIELD(mf_bo, map, 16);
CHECK_FIELD(mf_bo, no_sync, 24);
CHECK_FIELD(mf_bo, no_post_sync, 25);
CHECK_FIELD(mf_bo, client_mapped, 26);
CHECK_FIELD(mf_bo, shared_read, 27);
CHECK_FIELD(mf_bo, binning, 28);
CHECK_FIELD(mf_bo, upload_bytes, 32);
CHECK_FIELD(mf_bo, name, 36);
CHECK_FIELD(mf_bo, surface_id, 68);
CHECK_LAYOUT(pectin_client, 32, 8);
CHECK_FIELD(pectin_client, handle, 0);
CHECK_FIELD(pectin_client, va, 4);
CHECK_FIELD(pectin_client, size, 8);
CHECK_FIELD(pectin_client, surface_id, 12);
CHECK_FIELD(pectin_client, generation, 16);
CHECK_FIELD(pectin_client, clean, 24);
CHECK_FIELD(pectin_client, no_post_sync, 25);
CHECK_LAYOUT(pectin_raster_storage, 12, 4);
CHECK_FIELD(pectin_raster_storage, format, 0);
CHECK_FIELD(pectin_raster_storage, alpha_offset, 4);
CHECK_FIELD(pectin_raster_storage, separate_alpha, 8);
CHECK_FIELD(pectin_raster_storage, twin, 9);
CHECK_LAYOUT(pectin_foreign, 3208, 8);
CHECK_FIELD(pectin_foreign, buffers, 0);
CHECK_FIELD(pectin_foreign, generations, 2880);
CHECK_FIELD(pectin_foreign, count, 3200);
CHECK_LAYOUT(pectin_source, 48, 8);
CHECK_FIELD(pectin_source, image, 0);
CHECK_FIELD(pectin_source, pitch, 20);
CHECK_FIELD(pectin_source, alpha_pitch, 24);
CHECK_FIELD(pectin_source, cpu, 32);
CHECK_FIELD(pectin_source, alpha_cpu, 40);
CHECK_LAYOUT(pectin_binding, 24, 8);
CHECK_FIELD(pectin_binding, bo, 0);
CHECK_FIELD(pectin_binding, offset, 8);
CHECK_FIELD(pectin_binding, pitch, 12);
CHECK_FIELD(pectin_binding, alpha_offset, 16);
CHECK_FIELD(pectin_binding, alpha_pitch, 20);
CHECK_LAYOUT(pectin_snapshot, 72, 8);
CHECK_FIELD(pectin_snapshot, source, 0);
CHECK_FIELD(pectin_snapshot, binding, 48);
CHECK_LAYOUT(pectin_stage_plan, 20, 4);
CHECK_FIELD(pectin_stage_plan, kind, 0);
CHECK_FIELD(pectin_stage_plan, bytes, 4);
CHECK_FIELD(pectin_stage_plan, pitch, 8);
CHECK_FIELD(pectin_stage_plan, alpha_offset, 12);
CHECK_FIELD(pectin_stage_plan, alpha_pitch, 16);
CHECK_LAYOUT(pectin_storage, 12, 4);
CHECK_FIELD(pectin_storage, pool, 0);
CHECK_FIELD(pectin_storage, offset, 4);
CHECK_FIELD(pectin_storage, allocate, 8);
CHECK_LAYOUT(pectin_large_pool, 296, 8);
CHECK_FIELD(pectin_large_pool, buffers, 0);
CHECK_FIELD(pectin_large_pool, slots, 64);
CHECK_FIELD(pectin_large_pool, owners, 256);
CHECK_FIELD(pectin_large_pool, next, 288);
CHECK_LAYOUT(pectin_upload_pool, 720, 8);
CHECK_FIELD(pectin_upload_pool, large, 0);
CHECK_FIELD(pectin_upload_pool, small, 296);
CHECK_FIELD(pectin_upload_pool, attempted, 488);
CHECK_FIELD(pectin_upload_pool, cache, 512);
CHECK_FIELD(pectin_upload_pool, capacity, 520);
CHECK_FIELD(pectin_upload_pool, compact, 528);
CHECK_LAYOUT(pectin_upload_ops, 16, 8);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_upload_ops, create, 0);
CHECK_FIELD(pectin_upload_ops, destroy, 8);
#else
CHECK_FIELD(pectin_upload_ops, device, 0);
CHECK_FIELD(pectin_upload_ops, log, 8);
#endif
CHECK_LAYOUT(pectin_upload_data, 48, 8);
CHECK_FIELD(pectin_upload_data, image, 0);
CHECK_FIELD(pectin_upload_data, pitch, 20);
CHECK_FIELD(pectin_upload_data, second_pitch, 24);
CHECK_FIELD(pectin_upload_data, pixels, 32);
CHECK_FIELD(pectin_upload_data, second, 40);
CHECK_LAYOUT(pectin_stream_buffers, 24, 8);
CHECK_FIELD(pectin_stream_buffers, compact, 0);
CHECK_FIELD(pectin_stream_buffers, vertex, 8);
CHECK_FIELD(pectin_stream_buffers, params, 16);
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
