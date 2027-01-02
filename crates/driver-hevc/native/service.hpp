#pragma once
#include "hevc_uapi.h"
#include "hevcfe.h"
#include <stddef.h>

namespace pectin::hevc::service {
// Only counts and presence flags cross the request boundary. Session progress
// stays under the driver lock and is zeroed with the rest of the allocation.
struct Request {
    uint32_t inputs, input_bytes, outputs, output_bytes;
    bool asynchronous, scalar_input, structure_input, input_descriptor;
    bool scalar_output, structure_output, output_descriptor;
};
struct Picture {
    uint8_t frame, count, collocated, motion;
    uint8_t references[MH_MAX_REFS];
};
struct FrameStatus {
    uint64_t writer;
    uint8_t accepted, actual, accepted_motion, actual_motion;
};
struct Completion { uint64_t serial; uint32_t state, micros; };
struct Progress {
    uint32_t count;
    Completion history[16];
    FrameStatus frames[MH_MAX_FRAMES];
};

static_assert(MH_SEL_QUERY == 32 && MH_SEL_OPEN == 33 && MH_SEL_SUBMIT == 34 &&
              MH_SEL_WAIT == 35 && MH_SEL_CLOSE == 36 && MH_PENDING == 0 && MH_DONE == 1);
static_assert(sizeof(mh_open) == 120 && sizeof(mh_caps) == 32);
static_assert(sizeof(Request) == 24 && alignof(Request) == 4);
static_assert(offsetof(Request, inputs) == 0 && offsetof(Request, input_bytes) == 4);
static_assert(offsetof(Request, outputs) == 8 && offsetof(Request, output_bytes) == 12);
static_assert(offsetof(Request, asynchronous) == 16 && offsetof(Request, scalar_input) == 17);
static_assert(offsetof(Request, structure_input) == 18 && offsetof(Request, input_descriptor) == 19);
static_assert(offsetof(Request, scalar_output) == 20 && offsetof(Request, structure_output) == 21);
static_assert(offsetof(Request, output_descriptor) == 22);
static_assert(sizeof(Picture) == 20 && alignof(Picture) == 1);
static_assert(offsetof(Picture, frame) == 0 && offsetof(Picture, count) == 1);
static_assert(offsetof(Picture, collocated) == 2 && offsetof(Picture, motion) == 3);
static_assert(offsetof(Picture, references) == 4);
static_assert(sizeof(FrameStatus) == 16 && alignof(FrameStatus) == 8);
static_assert(offsetof(FrameStatus, writer) == 0 && offsetof(FrameStatus, accepted) == 8);
static_assert(offsetof(FrameStatus, actual) == 9 && offsetof(FrameStatus, accepted_motion) == 10);
static_assert(offsetof(FrameStatus, actual_motion) == 11);
static_assert(sizeof(Completion) == 16 && alignof(Completion) == 8);
static_assert(offsetof(Completion, serial) == 0 && offsetof(Completion, state) == 8);
static_assert(offsetof(Completion, micros) == 12);
static_assert(sizeof(Progress) == 584 && alignof(Progress) == 8);
static_assert(offsetof(Progress, count) == 0 && offsetof(Progress, history) == 8);
static_assert(offsetof(Progress, frames) == 264);

extern "C" bool pectin_hevc_request(uint32_t selector, const Request *) noexcept;
extern "C" bool pectin_hevc_enqueue(Progress *, const Picture *, uint64_t serial) noexcept;
extern "C" bool pectin_hevc_begin(Progress *, const Picture *) noexcept;
extern "C" void pectin_hevc_finish(Progress *, const Picture *, Completion) noexcept;
extern "C" Completion pectin_hevc_completion(const Progress *, uint64_t serial) noexcept;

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
static_assert(HFE_MAX_SIDE == 4096 && HFE_MAX_LUMA == 8912896 && HFE_MIN_IOVA == 0x10000);
static_assert(HFE_MAX_SLOTS == 32 && HFE_MAX_REFS == 16);
static_assert(sizeof(hfe_write) == 8 && alignof(hfe_write) == 4);
static_assert(offsetof(hfe_write, reg) == 0 && offsetof(hfe_write, value) == 4);
static_assert(sizeof(hfe_sizes) == 44 && alignof(hfe_sizes) == 4);
static_assert(offsetof(hfe_sizes, columns) == 0 && offsetof(hfe_sizes, column_height) == 4);
static_assert(offsetof(hfe_sizes, luma_pitch) == 8 && offsetof(hfe_sizes, chroma_offset) == 12);
static_assert(offsetof(hfe_sizes, output) == 16 && offsetof(hfe_sizes, motion_pitch) == 20);
static_assert(offsetof(hfe_sizes, motion) == 24 && offsetof(hfe_sizes, prediction) == 28);
static_assert(offsetof(hfe_sizes, coefficients) == 32 && offsetof(hfe_sizes, fifo) == 36);
static_assert(offsetof(hfe_sizes, bitstream) == 40);
static_assert(sizeof(hfe_window) == 16 && alignof(hfe_window) == 8);
static_assert(offsetof(hfe_window, iova) == 0 && offsetof(hfe_window, size) == 8);
static_assert(sizeof(hfe_buffers) == 1616 && alignof(hfe_buffers) == 8);
static_assert(offsetof(hfe_buffers, fifo) == 0 && offsetof(hfe_buffers, bitstream) == 16);
static_assert(offsetof(hfe_buffers, prediction) == 32 && offsetof(hfe_buffers, coefficients) == 48);
static_assert(offsetof(hfe_buffers, luma_pitch) == 64 && offsetof(hfe_buffers, chroma_pitch) == 68);
static_assert(offsetof(hfe_buffers, motion_pitch) == 72 && offsetof(hfe_buffers, slot[0].luma) == 80);
static_assert(offsetof(hfe_buffers, slot[0].chroma) == 96 && offsetof(hfe_buffers, slot[0].motion) == 112);
static_assert(offsetof(hfe_buffers, slot[1]) == 128);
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
                                   Picture *, hfe_write (*one)[HFE_PHASE1_WRITES],
                                   hfe_write (*two)[HFE_PHASE2_WRITES]) noexcept;
} // namespace pectin::hevc::service
