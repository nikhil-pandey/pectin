/* Compositor queue entries under g_lock. Native storage is slot-local
 * and remains available through the sequence wait and any post-sync. */
#ifndef PECTIN_FLIGHT_H
#define PECTIN_FLIGHT_H
#include "storage.h"
#include "submission.h"

struct pectin_publication {
   uint64_t sequence, submitted, sync_bytes;
   uint32_t draws, width, height, ops, small, large;
   bool post, user_sync, big;
};
struct pectin_flight {
   struct mf_bo target;
   uint64_t sequence, submitted; /* submission timestamp in ns */
   uint32_t draws, width, height, ops, textures;
   uint32_t texture_kib, upload_kib, sync_kib;
   bool post, user_sync;
};
struct pectin_flights {
   struct pectin_slots slots;
   bool pending[24], cache_readers[24];
   struct pectin_flight jobs[24];
};
enum { PECTIN_WAIT_IDLE, PECTIN_WAIT_SEQUENCE, PECTIN_WAIT_SKIP_SYNC, PECTIN_WAIT_CACHE_SYNC };
struct pectin_timing { uint64_t total, submission, wait, batches; };

/* Synchronous operations under g_lock. Rust snapshots the failure before
 * releasing receipts. The comparison supplies its own description callbacks.
 * BOs and the IOKit client stay live through completion and any post-sync.
 * No callback retains pointers. */
struct mf_iokit;
struct pectin_order;
struct drawn;
struct pectin_ws_failure { uint64_t number, seconds; };
struct pectin_wait_ops {
   struct pectin_flights *queue;
   const uint32_t *parts;
   uint64_t (*now_us)(void);
   const struct pectin_order *order;
   struct drawn *drawn;
   struct pectin_recovery *recovery;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*report)(const char *, struct pectin_ws_failure);
   void (*describe_wait)(int index, char *, size_t);
   uint64_t (*now_ns)(void);
#else
   const struct mf_iokit *client;
#endif
};

#ifdef PECTIN_COMPOSITOR_COMPARISON
void pectin_wait_slot(const struct pectin_wait_ops *, struct mf_iokit *, int index);
void pectin_wait_all(const struct pectin_wait_ops *, struct mf_iokit *, bool traced);
int pectin_publish_submission(struct pectin_flights *, struct mf_bo target, const struct pectin_foreign *,
                              struct pectin_publication);
uint32_t pectin_start_wait(struct pectin_flights *, int index);
uint64_t pectin_latest_submission(const struct pectin_flights *, bool dead, bool held);
struct pectin_timing pectin_job_time(struct pectin_timing, uint64_t start, uint64_t end, bool waiting);
#endif

/* The closed recording retains its clear color until destruction. The
 * history and upload pool are disjoint from it. The mixer reads its
 * inputs synchronously. The current slot supplies the active streams.
 * Every non-null stream or upload BO has a writable upload_bytes field
 * until V3D encodes the job. The target and twin stay initialized through
 * publication. Callbacks run under g_lock and retain no borrowed pointers. */
enum { PECTIN_OVERFLOW, PECTIN_FAILED_SYNC, PECTIN_FAILED_ASYNC };
struct pectin_finish {
   const struct pectin_wait_ops *waits;
   void *const *client;
   const struct pectin_foreign *sources;
   struct pectin_history *synced;
   const struct mf_bo *target;
   const uint32_t *twin;
   uint64_t (*mix)(uint64_t, const void *, size_t);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*trace_picture)(bool same);
#endif
   const struct pectin_upload_pool *uploads;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct pectin_stream_buffers (*streams)(void);
#else
   const struct pectin_stream_storage *streams;
#endif
   struct mf_job *job;
   struct mf_device *device;
   const bool *job_failed;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*describe_submission)(uint32_t fault, char *, size_t);
   void (*trace)(int slot, uint64_t elapsed_us, int load, uint64_t render_px, bool big);
#endif
};
#ifdef PECTIN_COMPOSITOR_COMPARISON
void pectin_finish_batch(const struct pectin_order *, const struct pectin_finish *, bool discard, bool big);
#endif

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_publication, 56, 8);
CHECK_FIELD(pectin_publication, sequence, 0);
CHECK_FIELD(pectin_publication, submitted, 8);
CHECK_FIELD(pectin_publication, sync_bytes, 16);
CHECK_FIELD(pectin_publication, draws, 24);
CHECK_FIELD(pectin_publication, width, 28);
CHECK_FIELD(pectin_publication, height, 32);
CHECK_FIELD(pectin_publication, ops, 36);
CHECK_FIELD(pectin_publication, small, 40);
CHECK_FIELD(pectin_publication, large, 44);
CHECK_FIELD(pectin_publication, post, 48);
CHECK_FIELD(pectin_publication, user_sync, 49);
CHECK_FIELD(pectin_publication, big, 50);
CHECK_LAYOUT(pectin_flight, 128, 8);
CHECK_FIELD(pectin_flight, target, 0);
CHECK_FIELD(pectin_flight, sequence, 72);
CHECK_FIELD(pectin_flight, submitted, 80);
CHECK_FIELD(pectin_flight, draws, 88);
CHECK_FIELD(pectin_flight, width, 92);
CHECK_FIELD(pectin_flight, height, 96);
CHECK_FIELD(pectin_flight, ops, 100);
CHECK_FIELD(pectin_flight, textures, 104);
CHECK_FIELD(pectin_flight, texture_kib, 108);
CHECK_FIELD(pectin_flight, upload_kib, 112);
CHECK_FIELD(pectin_flight, sync_kib, 116);
CHECK_FIELD(pectin_flight, post, 120);
CHECK_FIELD(pectin_flight, user_sync, 121);
CHECK_LAYOUT(pectin_flights, 3136, 8);
CHECK_FIELD(pectin_flights, slots, 0);
CHECK_FIELD(pectin_flights, pending, 16);
CHECK_FIELD(pectin_flights, cache_readers, 40);
CHECK_FIELD(pectin_flights, jobs, 64);
CHECK_LAYOUT(pectin_timing, 32, 8);
CHECK_FIELD(pectin_timing, total, 0);
CHECK_FIELD(pectin_timing, submission, 8);
CHECK_FIELD(pectin_timing, wait, 16);
CHECK_FIELD(pectin_timing, batches, 24);
CHECK_FIELD(pectin_wait_ops, queue, 0);
CHECK_FIELD(pectin_wait_ops, parts, 8);
CHECK_FIELD(pectin_wait_ops, now_us, 16);
CHECK_FIELD(pectin_wait_ops, order, 24);
CHECK_FIELD(pectin_wait_ops, drawn, 32);
CHECK_FIELD(pectin_wait_ops, recovery, 40);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_wait_ops, report, 48);
CHECK_FIELD(pectin_wait_ops, describe_wait, 56);
CHECK_LAYOUT(pectin_wait_ops, 72, 8);
CHECK_FIELD(pectin_wait_ops, now_ns, 64);
#else
CHECK_LAYOUT(pectin_wait_ops, 56, 8);
CHECK_FIELD(pectin_wait_ops, client, 48);
#endif
_Static_assert(MF_PART_DONE == 1, "synchronous receipt");
CHECK_FIELD(pectin_finish, waits, 0);
CHECK_FIELD(pectin_finish, client, 8);
CHECK_FIELD(pectin_finish, sources, 16);
CHECK_FIELD(pectin_finish, synced, 24);
CHECK_FIELD(pectin_finish, target, 32);
CHECK_FIELD(pectin_finish, twin, 40);
CHECK_FIELD(pectin_finish, mix, 48);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_finish, trace_picture, 56);
CHECK_FIELD(pectin_finish, uploads, 64);
CHECK_FIELD(pectin_finish, streams, 72);
CHECK_FIELD(pectin_finish, job, 80);
CHECK_FIELD(pectin_finish, device, 88);
CHECK_FIELD(pectin_finish, job_failed, 96);
CHECK_LAYOUT(pectin_finish, 120, 8);
CHECK_FIELD(pectin_finish, describe_submission, 104);
CHECK_FIELD(pectin_finish, trace, 112);
#else
CHECK_LAYOUT(pectin_finish, 96, 8);
CHECK_FIELD(pectin_finish, uploads, 56);
CHECK_FIELD(pectin_finish, streams, 64);
CHECK_FIELD(pectin_finish, job, 72);
CHECK_FIELD(pectin_finish, device, 80);
CHECK_FIELD(pectin_finish, job_failed, 88);
#endif
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
