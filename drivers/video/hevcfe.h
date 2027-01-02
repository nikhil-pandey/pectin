// HEVC memory and register records shared with the Rust driver.
// Decoder state, syntax and status codes are internal to Rust.
#pragma once
#include <stdint.h>

#define HFE_MAX_SLOTS 32        // frame buffers the caller may register
#define HFE_MAX_REFS 16         // hardware reference entries
#define HFE_MAX_LUMA 8912896    // MaxLumaPs of level 5 to 5.2
#define HFE_MAX_SIDE 4096
#define HFE_PHASE1_WRITES 6
#define HFE_PHASE2_WRITES 80
#define HFE_MIN_IOVA 0x10000u   // lowest usable decoder address

struct hfe_write { uint32_t reg, value; };

struct hfe_sizes {              // bytes unless stated
    uint32_t columns, column_height, luma_pitch, chroma_offset, output;
    uint32_t motion_pitch, motion, prediction, coefficients, fifo, bitstream;
};
struct hfe_window { uint64_t iova; uint64_t size; };
struct hfe_buffers {
    struct hfe_window fifo, bitstream, prediction, coefficients;
    uint32_t luma_pitch, chroma_pitch, motion_pitch;    // SAND column strides
    struct { struct hfe_window luma, chroma, motion; } slot[HFE_MAX_SLOTS];
};
