/* Per-job compositor recording state, protected by g_lock. A parked copy
 * acquires the original's pending receipts when the transfer completes. */
#ifndef PECTIN_RECORDING_H
#define PECTIN_RECORDING_H
#include "display.h"
#include "picture.h"
#include "submission.h"

enum { PECTIN_UPLOAD_SNAPSHOTS = 32 };

struct pectin_recording {
   struct pectin_draw_progress progress;
   struct pectin_target_key target;
   bool active;
   uint32_t parts, small, large, uploads;
   /* An incomplete picture has hash 0. Match only the generation from
    * before the batch against the last writer's generation. */
   uint64_t hash, before, after;
   uint64_t *receipts[12];
};

void pectin_begin_recording(struct pectin_recording *, struct pectin_target_key, uint32_t surface_id, uint64_t generation);
void pectin_record_write(struct pectin_recording *, uint32_t handle, uint64_t generation);
void pectin_record_upload(struct pectin_recording *, struct pectin_snapshot uploads[PECTIN_UPLOAD_SNAPSHOTS],
                          struct pectin_snapshot entry, uint32_t bytes, bool large);
bool pectin_can_share(const struct pectin_recording *, struct pectin_target_key, bool held, bool adding);
/* After mf_job_call succeeds, lend the aligned receipt until its release store. */
void pectin_record_part(struct pectin_recording *, uint64_t *receipt, uint32_t draws);
void pectin_publish_parts(struct pectin_recording *, uint64_t value);
struct pectin_order;
void pectin_publish_recording(const struct pectin_order *, const struct pectin_foreign *, struct pectin_history *,
                               uint32_t target, uint64_t receipt);
void pectin_lose_recordings(struct pectin_recording *, struct pectin_recording *, struct pectin_slots *, struct drawn[256]);
void pectin_transfer_recording(struct pectin_recording *source, struct pectin_slots *, bool restoring);
bool pectin_close_recording(struct pectin_recording *, bool *cache_used);
bool pectin_repeat_candidate(const struct pectin_recording *, bool clear, bool failed);
bool pectin_remember_picture(const struct pectin_recording *, struct drawn[256], const float color[4],
                             uint64_t (*mix)(uint64_t, const void *, size_t));

_Static_assert(PECTIN_UPLOAD_SNAPSHOTS == 32, "recording.rs upload capacity");
_Static_assert(MF_PART_FAILED == UINT64_MAX && _Alignof(uint64_t) == 8, "AIR receipt");
_Static_assert(sizeof(struct pectin_recording) == 192 && _Alignof(struct pectin_recording) == 8, "recording");
#define CHECK_FIELD(field, offset) _Static_assert(offsetof(struct pectin_recording, field) == offset, #field)
CHECK_FIELD(progress, 0);
CHECK_FIELD(target, 16);
CHECK_FIELD(active, 52);
CHECK_FIELD(parts, 56);
CHECK_FIELD(small, 60);
CHECK_FIELD(large, 64);
CHECK_FIELD(uploads, 68);
CHECK_FIELD(hash, 72);
CHECK_FIELD(before, 80);
CHECK_FIELD(after, 88);
CHECK_FIELD(receipts, 96);
#undef CHECK_FIELD
#endif
