// Keep the original client records and the kernel wire layouts checked
// against kern_ffi.rs, the target SDK and hevc_uapi.h.
#include "../../media/hevc/src/hevc_uapi.h"
#include <IOKit/IOKitLib.h>
#include <stddef.h>

_Static_assert(kIOMapAnywhere == 1 && kIOMapCopybackCache == 0x300, "map options");
_Static_assert((uint32_t)kIOReturnBusy == 0xe00002d5 && (uint32_t)kIOReturnNoResources == 0xe00002be &&
               (uint32_t)kIOReturnNoSpace == 0xe00002db, "submission status");
_Static_assert((uint32_t)kIOReturnTimeout == 0xe00002d6 && (uint32_t)kIOReturnAborted == 0xe00002eb, "wait status");
_Static_assert(MH_VERSION == 1 && MH_SEL_QUERY == 32 && MH_SEL_OPEN == 33 && MH_SEL_SUBMIT == 34 &&
               MH_SEL_WAIT == 35 && MH_SEL_CLOSE == 36 && MH_MAX_FIFO == 8192, "V3D methods");
_Static_assert(MH_PENDING == 0 && MH_DONE == 1 && MH_ERROR == 2 && MH_TIMEOUT == 3 && MH_DEAD == 4, "states");

struct mhk { uint32_t conn; };              // one user client per decoder
struct mhk_buffer { uint32_t handle; uint8_t *map; size_t size, mapped; };
enum mhk_result { MHK_OK, MHK_BUSY, MHK_FAILED };
_Static_assert(sizeof(struct mhk) == 4 && _Alignof(struct mhk) == 4 && offsetof(struct mhk, conn) == 0, "client");
_Static_assert(sizeof(struct mhk_buffer) == 32 && _Alignof(struct mhk_buffer) == 8, "buffer");
_Static_assert(offsetof(struct mhk_buffer, handle) == 0 && offsetof(struct mhk_buffer, map) == 8, "mapping");
_Static_assert(offsetof(struct mhk_buffer, size) == 16 && offsetof(struct mhk_buffer, mapped) == 24, "sizes");
#define FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
_Static_assert(_Alignof(struct mh_caps) == 4, "mh_caps");
FIELD(mh_caps, version, 0);
FIELD(mh_caps, available, 4);
FIELD(mh_caps, max_width, 8);
FIELD(mh_caps, max_height, 12);
FIELD(mh_caps, max_luma, 16);
FIELD(mh_caps, max_depth, 20);
FIELD(mh_caps, max_sessions, 24);
FIELD(mh_caps, reserved, 28);
_Static_assert(_Alignof(struct mh_open) == 4, "mh_open");
FIELD(mh_open, version, 0);
FIELD(mh_open, width, 4);
FIELD(mh_open, height, 8);
FIELD(mh_open, depth, 12);
FIELD(mh_open, frames, 16);
FIELD(mh_open, bitstreams, 20);
FIELD(mh_open, frame_bo, 24);
FIELD(mh_open, bitstream_bo, 104);
_Static_assert(_Alignof(struct mh_job) == 4, "mh_job");
FIELD(mh_job, version, 0);
FIELD(mh_job, session, 4);
FIELD(mh_job, bitstream, 8);
FIELD(mh_job, bitstream_bytes, 12);
FIELD(mh_job, fifo_entries, 16);
FIELD(mh_job, poc, 20);
FIELD(mh_job, config2, 24);
FIELD(mh_job, segments, 28);
FIELD(mh_job, ref_long, 32);
FIELD(mh_job, frame, 36);
FIELD(mh_job, write_motion, 37);
FIELD(mh_job, has_collocated, 38);
FIELD(mh_job, collocated, 39);
FIELD(mh_job, ref_count, 40);
FIELD(mh_job, log2_ctb, 41);
FIELD(mh_job, reserved, 42);
FIELD(mh_job, ref_frame, 44);
FIELD(mh_job, ref_poc, 60);
_Static_assert(sizeof(enum mhk_result) == 4 && sizeof(enum mh_state) == 4, "return types");

struct packed_job {
    struct mh_job job;
    uint8_t fifo[MH_MAX_FIFO * sizeof(uint64_t)];
};
FIELD(packed_job, fifo, 124);
