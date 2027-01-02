// Verify the native side of the decoder layouts in crates/hevc-bitstream/src/types.rs.
#include "../../media/hevc/lib/hevcfe.h"

#define LAYOUT(name, bytes, alignment) \
    _Static_assert(sizeof(struct hfe_##name) == bytes && _Alignof(struct hfe_##name) == alignment, #name)
#define FIELD(name, field, offset) _Static_assert(offsetof(struct hfe_##name, field) == offset, #name "." #field)

LAYOUT(config, 12, 4);
FIELD(config, max_level_idc, 4);
FIELD(config, drop_prior_on_cra, 8);
LAYOUT(rps, 68, 4);
LAYOUT(scaling, 1000, 1);
LAYOUT(vui, 40, 4);
LAYOUT(vps, 16, 4);
LAYOUT(sps, 5596, 4);
FIELD(sps, id, 1);
FIELD(sps, depth_luma, 8);
FIELD(sps, max_dpb, 11);
FIELD(sps, width, 40);
FIELD(sps, crop, 48);
FIELD(sps, vui, 136);
FIELD(sps, rps, 1176);
LAYOUT(pps, 1120, 2);
FIELD(pps, sps_id, 2);
FIELD(pps, scaling, 120);
LAYOUT(weight, 12, 2);
LAYOUT(slice, 640, 8);
FIELD(slice, type, 4);
FIELD(slice, cabac_init, 79);
FIELD(slice, qp, 91);
FIELD(slice, w, 276);
LAYOUT(frame, 24, 8);
FIELD(frame, reference, 1);
FIELD(frame, poc, 12);
FIELD(frame, serial, 16);
LAYOUT(picture, 128, 8);
FIELD(picture, poc, 8);
FIELD(picture, slot, 12);
FIELD(picture, ref_slot, 19);
FIELD(picture, ref_poc, 36);
FIELD(picture, commands, 108);
FIELD(picture, config2, 112);
FIELD(picture, width, 116);
FIELD(picture, log2_ctb, 123);
LAYOUT(output, 80, 8);
FIELD(output, slot, 12);
FIELD(output, crop, 16);
FIELD(output, vui, 40);
LAYOUT(decoder, 173888, 8);
FIELD(decoder, sps, 272);
FIELD(decoder, pps, 95404);
FIELD(decoder, need_irap, 168204);
FIELD(decoder, sequence_start, 168205);
FIELD(decoder, dpb, 168232);
FIELD(decoder, output, 169000);
FIELD(decoder, busy, 171568);
FIELD(decoder, picture, 171704);
FIELD(decoder, next_rps, 173820);
LAYOUT(fifo, 16, 8);
FIELD(fifo, capacity, 8);
FIELD(fifo, count, 12);
