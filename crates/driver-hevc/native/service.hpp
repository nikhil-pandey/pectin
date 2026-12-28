#pragma once
#include "hevc_uapi.h"
#include <stddef.h>

namespace pectin::hevc::service {
struct Window {
    uint64_t bytes, next;
};

struct Preparation {
    uint32_t config2;
    uint16_t ctb_rows;
    uint8_t repeat, collocated_frame;
};

static_assert(MH_VERSION == 1 && MH_MAX_FRAMES == 20 && MH_MAX_BITSTREAMS == 4 && MH_MAX_REFS == 16);
static_assert(MH_MAX_FIFO == 8192 && MH_BITSTREAM_BASE == 0x10000);
static_assert(sizeof(Window) == 16 && alignof(Window) == 8);
static_assert(offsetof(Window, bytes) == 0 && offsetof(Window, next) == 8);
static_assert(sizeof(Preparation) == 8 && alignof(Preparation) == 4);
static_assert(offsetof(Preparation, config2) == 0 && offsetof(Preparation, ctb_rows) == 4);
static_assert(offsetof(Preparation, repeat) == 6 && offsetof(Preparation, collocated_frame) == 7);
static_assert(sizeof(mh_job) == 124 && alignof(mh_job) == 4);
static_assert(offsetof(mh_job, version) == 0 && offsetof(mh_job, session) == 4);
static_assert(offsetof(mh_job, bitstream) == 8 && offsetof(mh_job, bitstream_bytes) == 12);
static_assert(offsetof(mh_job, fifo_entries) == 16 && offsetof(mh_job, poc) == 20);
static_assert(offsetof(mh_job, config2) == 24 && offsetof(mh_job, segments) == 28);
static_assert(offsetof(mh_job, ref_long) == 32 && offsetof(mh_job, frame) == 36);
static_assert(offsetof(mh_job, write_motion) == 37 && offsetof(mh_job, has_collocated) == 38);
static_assert(offsetof(mh_job, collocated) == 39 && offsetof(mh_job, ref_count) == 40);
static_assert(offsetof(mh_job, log2_ctb) == 41 && offsetof(mh_job, reserved) == 42);
static_assert(offsetof(mh_job, ref_frame) == 44 && offsetof(mh_job, ref_poc) == 60);

extern "C" Window pectin_hevc_window(uint64_t start, uint64_t size, bool pad) noexcept;
extern "C" uint32_t pectin_hevc_segment(uint64_t physical, uint64_t length, bool table) noexcept;
extern "C" bool pectin_hevc_open(uint32_t version, uint32_t frames, uint32_t streams) noexcept;
extern "C" bool pectin_hevc_submission(const mh_job *, size_t size) noexcept;
// Only the reserved stream's private kernel copy is relocated. The session
// stays live and no other thread or device uses this FIFO until publication.
extern "C" bool pectin_hevc_prepare(const mh_job *, uint32_t frames, uint32_t depth, uint32_t height,
                                    uint64_t source, uint64_t *fifo, Preparation *) noexcept;
} // namespace pectin::hevc::service
