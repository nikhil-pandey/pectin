#pragma once
#include "hevc_uapi.h"
extern "C" {
#include "hevcfe.h"
}
#include <stddef.h>

namespace pectin::hevc::service {
struct Layout {
    uint64_t at, padding;
    uint32_t step, streams, frames, stream_bytes[MH_MAX_BITSTREAMS], tables;
};

enum class Descriptor : uint32_t { done, stream, commands, prediction, coefficients, frame, motion };
struct Mapping {
    uint64_t start, offset, bytes;
    Descriptor descriptor;
    uint32_t index;
};

struct Preparation {
    uint32_t config2;
    uint16_t ctb_rows;
    uint8_t repeat, collocated_frame;
};

static_assert(MH_VERSION == 1 && MH_MAX_FRAMES == 20 && MH_MAX_BITSTREAMS == 4 && MH_MAX_REFS == 16);
static_assert(MH_MAX_FIFO == 8192 && MH_BITSTREAM_BASE == 0x10000);
static_assert(sizeof(Layout) == 48 && alignof(Layout) == 8);
static_assert(offsetof(Layout, at) == 0 && offsetof(Layout, padding) == 8);
static_assert(offsetof(Layout, step) == 16 && offsetof(Layout, streams) == 20);
static_assert(offsetof(Layout, frames) == 24 && offsetof(Layout, stream_bytes) == 28);
static_assert(offsetof(Layout, tables) == 44);
static_assert(sizeof(Mapping) == 32 && alignof(Mapping) == 8);
static_assert(offsetof(Mapping, start) == 0 && offsetof(Mapping, offset) == 8);
static_assert(offsetof(Mapping, bytes) == 16 && offsetof(Mapping, descriptor) == 24);
static_assert(offsetof(Mapping, index) == 28);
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

extern "C" Mapping pectin_hevc_next(Layout *, const struct hfe_sizes *, hfe_buffers *,
                                    hfe_window (*)[MH_MAX_BITSTREAMS], hfe_window (*)[MH_MAX_BITSTREAMS]) noexcept;
extern "C" uint32_t pectin_hevc_segment(uint64_t physical, uint64_t length, bool table) noexcept;
extern "C" bool pectin_hevc_open(uint32_t version, uint32_t frames, uint32_t streams) noexcept;
extern "C" bool pectin_hevc_submission(const mh_job *, size_t size) noexcept;
// Only the reserved stream's private kernel copy is relocated. The session
// stays live and no other thread or device uses this FIFO until publication.
extern "C" bool pectin_hevc_prepare(const mh_job *, uint32_t frames, uint32_t depth, uint32_t height,
                                    uint64_t source, uint64_t *fifo, Preparation *) noexcept;
} // namespace pectin::hevc::service
