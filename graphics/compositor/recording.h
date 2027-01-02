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

#ifdef PECTIN_COMPOSITOR_COMPARISON
void pectin_begin_recording(struct pectin_recording *, struct pectin_target_key, uint32_t surface_id, uint64_t generation);
void pectin_record_write(struct pectin_recording *, uint32_t handle, uint64_t generation);
void pectin_lose_recordings(struct pectin_recording *, struct pectin_recording *, struct pectin_slots *, struct drawn[256]);
#endif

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
