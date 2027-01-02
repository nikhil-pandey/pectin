// Match the compile-time assertions in crates/hevc-registers/src/abi.rs.
#include "../../drivers/video/hevcfe.h"

_Static_assert(HFE_MAX_SLOTS == 32 && HFE_MAX_REFS == 16 && HFE_MAX_ACTIVE == 15, "references");
_Static_assert(HFE_PHASE1_WRITES == 6 && HFE_PHASE2_WRITES == 80, "register lists");
_Static_assert(HFE_MAX_SIDE == 4096 && HFE_MAX_LUMA == 8912896 && HFE_MAX_SEGMENTS == 600, "picture limits");
_Static_assert(HFE_MIN_IOVA == 0x10000, "address space");
_Static_assert(sizeof(enum hfe_status) == 4 && _Alignof(enum hfe_status) == 4, "status ABI");
_Static_assert(HFE_OK == 0 && HFE_E_ARGUMENT == 2 && HFE_E_BIT_DEPTH == 11 &&
               HFE_E_SIZE == 12 && HFE_E_ADDRESS == 24, "status values");

#define LAYOUT(type, bytes, alignment) \
    _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
    _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

LAYOUT(hfe_sizes, 44, 4);
FIELD(hfe_sizes, columns, 0);
FIELD(hfe_sizes, column_height, 4);
FIELD(hfe_sizes, luma_pitch, 8);
FIELD(hfe_sizes, chroma_offset, 12);
FIELD(hfe_sizes, output, 16);
FIELD(hfe_sizes, motion_pitch, 20);
FIELD(hfe_sizes, motion, 24);
FIELD(hfe_sizes, prediction, 28);
FIELD(hfe_sizes, coefficients, 32);
FIELD(hfe_sizes, fifo, 36);
FIELD(hfe_sizes, bitstream, 40);

LAYOUT(hfe_picture, 128, 8);
FIELD(hfe_picture, serial, 0);
FIELD(hfe_picture, poc, 8);
FIELD(hfe_picture, slot, 12);
FIELD(hfe_picture, shown, 13);
FIELD(hfe_picture, irap, 14);
FIELD(hfe_picture, write_motion, 15);
FIELD(hfe_picture, has_collocated, 16);
FIELD(hfe_picture, collocated, 17);
FIELD(hfe_picture, ref_count, 18);
FIELD(hfe_picture, ref_slot, 19);
FIELD(hfe_picture, ref_poc, 36);
FIELD(hfe_picture, ref_long, 100);
FIELD(hfe_picture, segments, 104);
FIELD(hfe_picture, commands, 108);
FIELD(hfe_picture, config2, 112);
FIELD(hfe_picture, width, 116);
FIELD(hfe_picture, height, 118);
FIELD(hfe_picture, ctb_rows, 120);
FIELD(hfe_picture, depth, 122);
FIELD(hfe_picture, log2_ctb, 123);

LAYOUT(hfe_window, 16, 8);
FIELD(hfe_window, iova, 0);
FIELD(hfe_window, size, 8);

LAYOUT(hfe_buffers, 1616, 8);
FIELD(hfe_buffers, fifo, 0);
FIELD(hfe_buffers, bitstream, 16);
FIELD(hfe_buffers, prediction, 32);
FIELD(hfe_buffers, coefficients, 48);
FIELD(hfe_buffers, luma_pitch, 64);
FIELD(hfe_buffers, chroma_pitch, 68);
FIELD(hfe_buffers, motion_pitch, 72);
FIELD(hfe_buffers, slot[0].luma, 80);
FIELD(hfe_buffers, slot[0].chroma, 96);
FIELD(hfe_buffers, slot[0].motion, 112);
FIELD(hfe_buffers, slot[1], 128);

LAYOUT(hfe_write, 8, 4);
FIELD(hfe_write, reg, 0);
FIELD(hfe_write, value, 4);
