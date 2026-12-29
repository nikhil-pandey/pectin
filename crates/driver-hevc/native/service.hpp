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

struct Decode {
    uint32_t width, height, depth, frames;
    uint64_t source;
    hfe_window fifo;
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
static_assert(sizeof(Decode) == 40 && alignof(Decode) == 8);
static_assert(offsetof(Decode, width) == 0 && offsetof(Decode, height) == 4);
static_assert(offsetof(Decode, depth) == 8 && offsetof(Decode, frames) == 12);
static_assert(offsetof(Decode, source) == 16 && offsetof(Decode, fifo) == 24);
static_assert(HFE_PHASE1_WRITES == 6 && HFE_PHASE2_WRITES == 80);
static_assert(sizeof(hfe_write) == 8 && alignof(hfe_write) == 4 && offsetof(hfe_write, value) == 4);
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
extern "C" bool pectin_hevc_open(uint32_t version, uint32_t frames, uint32_t streams,
                                 uint32_t width, uint32_t height, uint32_t depth, struct hfe_sizes *) noexcept;
extern "C" bool pectin_hevc_submission(const mh_job *, size_t size) noexcept;
// Only the reserved stream's private kernel copy is relocated. The session
// stays live and no other thread or device uses this FIFO until publication.
extern "C" bool pectin_hevc_accept(const mh_job *, const Decode *, const hfe_buffers *, uint64_t *fifo,
                                   uint8_t (*refs)[MH_MAX_REFS], hfe_write (*one)[HFE_PHASE1_WRITES],
                                   hfe_write (*two)[HFE_PHASE2_WRITES], uint8_t *collocated) noexcept;
} // namespace pectin::hevc::service
