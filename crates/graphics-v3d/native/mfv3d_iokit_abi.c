/* Native pthread initializer, clock identifier and LP64 layout checks for
 * crates/graphics-v3d/src/iokit.rs. */
#include "mfv3d_iokit.h"
#include <pthread.h>
#include <stddef.h>
#include <time.h>

/* The scripted Rust kernel decodes the same selectors and fault words. */
_Static_assert(PECTIN_SUBMIT_TFU == 4 && PECTIN_SYNC_BUFFER == 7 &&
               PECTIN_SUBMIT_CL2 == 12 && PECTIN_SUBMIT_TFU2 == 13 &&
               PECTIN_WAIT_SEQNO == 14 && PECTIN_QUERY_QUEUE == 15, "queue selectors");
_Static_assert(PECTIN_JOB_SYNC_WRITTEN == 2 && PECTIN_QUEUE_FAULT == 6 &&
               PECTIN_FAULT_PAGE == 2 && PECTIN_FAULT_OTHER == 4, "queue flags and faults");
_Static_assert(offsetof(PectinTfuJob, iia) == 4 && offsetof(PectinTfuJob, ioa) == 20,
               "TFU addresses");

pthread_mutex_t pectin_v3d_writes_lock = PTHREAD_MUTEX_INITIALIZER;
const int pectin_v3d_monotonic = CLOCK_MONOTONIC;

#define FIELD(type, member, offset) \
   _Static_assert(offsetof(struct type, member) == offset, #type "." #member)

_Static_assert(sizeof(struct mf_iokit) == 184 && _Alignof(struct mf_iokit) == 8, "mf_iokit");
FIELD(mf_iokit, service, 0);
FIELD(mf_iokit, conn, 4);
FIELD(mf_iokit, info, 8);
FIELD(mf_iokit, last_job_us, 144);
FIELD(mf_iokit, last_kr, 152);
FIELD(mf_iokit, last_fault, 156);
FIELD(mf_iokit, live_bos, 160);
FIELD(mf_iokit, has_v2, 164);
FIELD(mf_iokit, queued_compute, 165);
FIELD(mf_iokit, render_pending, 168);
FIELD(mf_iokit, borrowed, 172);
FIELD(mf_iokit, wait_timeout_us, 176);
FIELD(mf_submit_cl, bo_handles, 32);
FIELD(mf_submit_cl, bo_handle_count, 288);
FIELD(mf_submit_cl, bo_nosync_mask, 296);
FIELD(mf_submit_cl, bo_upload_bytes, 304);
FIELD(mf_submit_cl, prefer_userspace_sync, 560);
FIELD(mf_submit_tfu, coef, 28);
FIELD(mf_submit_tfu, v71_ioc, 44);
FIELD(mf_submit_tfu, bo_handles, 48);
FIELD(mf_submit_tfu, bo_pre_nosync_mask, 64);
FIELD(mf_submit_tfu, bo_post_nosync_mask, 68);
FIELD(mf_submit_csd, cfg7, 28);
FIELD(mf_submit_csd, bo_handles, 32);
FIELD(mf_submit_csd, bo_handle_count, 288);
FIELD(mf_submit_csd, bo_pre_nosync_mask, 296);
FIELD(mf_submit_csd, bo_post_nosync_mask, 304);
