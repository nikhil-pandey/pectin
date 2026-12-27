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

/* Synchronous operations under g_lock. Only failed may access the queue
 * or change the recording. BOs and the IOKit client stay live through
 * completion and any post-sync. No callback unwinds or retains pointers. */
struct mf_iokit;
struct pectin_wait_ops {
   struct pectin_flights *queue;
   const uint32_t *parts;
   bool (*needs_wait)(const struct mf_submit_cl *, const struct mf_bo *, bool);
   uint64_t (*now_us)(void);
   bool (*wait)(struct mf_iokit *, uint64_t);
   uint64_t (*now_ns)(void);
   void (*latency)(uint64_t);
   void (*record_sync)(uint64_t, uint64_t, uint64_t, uint32_t, uint32_t);
   bool (*sync)(struct mf_iokit *, const struct mf_bo *);
   void (*failed)(int index);
};

void pectin_wait_slot(const struct pectin_wait_ops *, struct mf_iokit *, int index);
void pectin_wait_all(const struct pectin_wait_ops *, struct mf_iokit *, bool traced);
bool pectin_wait_dependencies(const struct pectin_wait_ops *, struct mf_iokit *, const struct mf_submit_cl *);
int pectin_publish_submission(struct pectin_flights *, struct mf_bo target, const struct pectin_foreign *,
                              struct pectin_publication);
uint32_t pectin_start_wait(struct pectin_flights *, int index);
uint64_t pectin_latest_submission(const struct pectin_flights *, bool dead, bool held);
struct pectin_timing pectin_job_time(struct pectin_timing, uint64_t start, uint64_t end, bool waiting);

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
CHECK_LAYOUT(pectin_wait_ops, 80, 8);
CHECK_FIELD(pectin_wait_ops, queue, 0);
CHECK_FIELD(pectin_wait_ops, parts, 8);
CHECK_FIELD(pectin_wait_ops, needs_wait, 16);
CHECK_FIELD(pectin_wait_ops, now_us, 24);
CHECK_FIELD(pectin_wait_ops, wait, 32);
CHECK_FIELD(pectin_wait_ops, now_ns, 40);
CHECK_FIELD(pectin_wait_ops, latency, 48);
CHECK_FIELD(pectin_wait_ops, record_sync, 56);
CHECK_FIELD(pectin_wait_ops, sync, 64);
CHECK_FIELD(pectin_wait_ops, failed, 72);
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
