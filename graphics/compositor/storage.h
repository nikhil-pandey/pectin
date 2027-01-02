/* WindowServer surface wrappers and CPU upload storage, under g_lock. */
#ifndef PECTIN_STORAGE_H
#define PECTIN_STORAGE_H
#include "batch.h"
#include "upload.h"
#include "mfv3d.h"

struct pectin_client {
   uint32_t handle, va, size, surface_id;
   uint64_t generation;
   bool clean, no_post_sync;
};
struct pectin_foreign {
   struct mf_bo buffers[40];
   uint64_t generations[40];
   uint32_t count;
};
/* Cached source addresses are identity keys. Never use them to access a
 * previous client's storage. */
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
   struct mf_device *device;
};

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
_Static_assert(MF_MAX_JOB_BOS == 64, "job BO capacity");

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
CHECK_LAYOUT(pectin_upload_ops, 8, 8);
CHECK_FIELD(pectin_upload_ops, device, 0);
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
