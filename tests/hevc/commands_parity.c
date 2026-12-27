// Compare the driver and user-space C implementations with the Rust entry points.
#include "../../media/hevc/lib/check.h"
#include "../../media/hevc/lib/internal.h"
#include <assert.h>
#include <stdio.h>

enum hfe_status driver_registers(const struct hfe_picture *, const struct hfe_buffers *,
                                 struct hfe_write *, struct hfe_write *);
enum hfe_status media_registers(const struct hfe_picture *, const struct hfe_buffers *,
                                struct hfe_write *, struct hfe_write *);
bool driver_check_fifo(const struct hfe_picture *, const struct hfe_buffers *, const uint64_t *);
bool media_check_fifo(const struct hfe_picture *, const struct hfe_buffers *, const uint64_t *);

static unsigned registers, accepted, rejected;

struct writes {
    struct hfe_write one[HFE_PHASE1_WRITES], two[HFE_PHASE2_WRITES];
};

static void compare_registers(const struct hfe_picture *p, const struct hfe_buffers *b,
                              enum hfe_status expected) {
    struct writes driver, media, rust, untouched;
    memset(&untouched, 0xa5, sizeof untouched);
    driver = media = rust = untouched;
    assert(driver_registers(p, b, driver.one, driver.two) == expected);
    assert(media_registers(p, b, media.one, media.two) == expected);
    assert(hfe_registers(p, b, rust.one, rust.two) == expected);
    assert(!memcmp(&driver, &media, sizeof driver));
    assert(!memcmp(&driver, &rust, sizeof driver));
    if (expected != HFE_OK) assert(!memcmp(&rust, &untouched, sizeof rust));
    ++registers;
}

static bool compare_fifo(const struct hfe_picture *p, const struct hfe_buffers *b, const uint64_t *words) {
    bool valid = driver_check_fifo(p, b, words);
    assert(media_check_fifo(p, b, words) == valid);
    assert(hfe_check_fifo(p, b, words) == valid);
    if (valid) ++accepted;
    else ++rejected;
    return valid;
}

static void check_buffers(struct hfe_picture p, struct hfe_buffers b) {
    compare_registers(&p, &b, HFE_OK);
    compare_registers(NULL, &b, HFE_E_ARGUMENT);
    compare_registers(&p, NULL, HFE_E_ARGUMENT);
    struct writes out;
    assert(hfe_registers(&p, &b, NULL, out.two) == HFE_E_ARGUMENT);
    assert(hfe_registers(&p, &b, out.one, NULL) == HFE_E_ARGUMENT);

    struct hfe_buffers changed = b;
    changed.prediction = b.coefficients;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    changed = b;
    changed.slot[0].luma = b.bitstream;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    changed = b;
    changed.motion_pitch++;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    changed = b;
    changed.fifo.size = p.commands * 8 - 1;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    changed = b;
    changed.bitstream.iova = (1ull << 32) - b.bitstream.size;
    compare_registers(&p, &changed, HFE_OK);
    changed.bitstream.size++;
    compare_registers(&p, &changed, HFE_E_ADDRESS);

    p.write_motion = p.has_collocated = p.ref_count = 1;
    memset(p.ref_slot, 1, sizeof p.ref_slot);
    compare_registers(&p, &b, HFE_OK);
    changed = b;
    changed.slot[1].motion = b.slot[0].motion;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    changed = b;
    changed.slot[1].chroma = b.slot[0].chroma;
    compare_registers(&p, &changed, HFE_E_ADDRESS);
    p.ref_slot[HFE_MAX_REFS - 1] = HFE_MAX_SLOTS;
    compare_registers(&p, &b, HFE_E_ARGUMENT);
    p.ref_slot[HFE_MAX_REFS - 1] = 1;
    p.collocated = 1;
    compare_registers(&p, &b, HFE_E_ARGUMENT);
    p.collocated = 0;
    p.ref_slot[0] = p.slot;
    compare_registers(&p, &b, HFE_E_ARGUMENT);
}

// Use the original emitter to cover both formats, partial edge blocks, tiles,
// wavefront context save/load, dependent slices and optional scaling data.
static void check_picture(unsigned depth, unsigned type, unsigned cols,
                          bool wavefront, bool split, bool scaling) {
    struct hfe_decoder decoder = {0};
    struct hfe_sps sps = {
        .width = cols * 16 - 8, .height = 40, .ctb_cols = cols, .ctb_rows = 3,
        .log2_min_cb = 3, .log2_ctb = 4, .log2_min_tb = 2, .log2_max_tb = 4,
        .depth_luma = depth, .depth_chroma = depth, .chroma_idc = 1,
        .pcm_depth_luma = depth, .pcm_depth_chroma = depth,
        .log2_min_pcm = 3, .log2_max_pcm = 4, .scaling_enabled = scaling,
    };
    memset(&sps.scaling, 16, sizeof sps.scaling);
    struct hfe_pps pps = {
        .cols = wavefront ? 1 : 2, .rows = 1, .wavefront = wavefront,
        .tiles = !wavefront, .weighted_bi = true, .log2_merge = 2,
    };
    decoder.col_bd[1] = wavefront ? cols : 2;
    decoder.col_bd[2] = cols;
    decoder.row_bd[1] = sps.ctb_rows;
    struct hfe_picture *p = &decoder.picture;
    *p = (struct hfe_picture){
        .width = sps.width, .height = sps.height, .depth = depth, .ctb_rows = sps.ctb_rows,
        .log2_ctb = sps.log2_ctb, .config2 = hfe_config2(&sps, &pps, false, false),
        .poc = -37, .ref_count = type != SLICE_I,
    };
    memset(p->ref_slot, p->ref_count, sizeof p->ref_slot);

    struct hfe_sizes sizes;
    assert(hfe_sizes(sps.width, sps.height, depth, &sizes) == HFE_OK);
    struct hfe_buffers buffers = {
        .fifo = {0x10000, sizes.fifo}, .bitstream = {0x20000, sizes.bitstream},
        .prediction = {0x30000, sizes.prediction}, .coefficients = {0x40000, sizes.coefficients},
        .luma_pitch = sizes.luma_pitch, .chroma_pitch = sizes.luma_pitch, .motion_pitch = sizes.motion_pitch,
    };
    for (unsigned i = 0; i < 2; ++i) {
        uint64_t base = 0x50000 + i * 0x20000;
        buffers.slot[i].luma = (struct hfe_window){base, sizes.output};
        buffers.slot[i].chroma = (struct hfe_window){base + sizes.chroma_offset, sizes.output - sizes.chroma_offset};
        buffers.slot[i].motion = (struct hfe_window){base + 0x10000, sizes.motion};
    }

    uint64_t words[8192];
    struct hfe_fifo fifo = {words, 8192, 0};
    struct hfe_slice slice = {
        .type = type, .qp = 26, .refs = {type != SLICE_I, type == SLICE_B},
        .max_merge = type == SLICE_I ? 0 : 5, .data_offset = 17, .data_bytes = 512,
    };
    hfe_emit_segment(&decoder, &fifo, &sps, &pps, &slice, buffers.bitstream.iova);
    ++p->segments;
    if (split) {
        hfe_emit_end(&decoder, &fifo, &sps, &pps, 1, 0, false);
        slice.address = 2;
        slice.dependent = 1;
        hfe_emit_segment(&decoder, &fifo, &sps, &pps, &slice, buffers.bitstream.iova + 1024);
        ++p->segments;
    }
    hfe_emit_end(&decoder, &fifo, &sps, &pps, cols - 1, sps.ctb_rows - 1, true);
    assert(fifo.count <= fifo.capacity);
    p->commands = fifo.count;
    check_buffers(*p, buffers);
    assert(compare_fifo(p, &buffers, words));
    assert(!compare_fifo(p, &buffers, NULL));
    assert(!compare_fifo(NULL, &buffers, words));
    assert(!compare_fifo(p, NULL, words));
    buffers.fifo.size = fifo.count * 8 - 1;
    assert(!compare_fifo(p, &buffers, words));
    buffers.fifo.size = sizes.fifo;
    buffers.bitstream.size = slice.data_bytes;
    assert(!compare_fifo(p, &buffers, words));
    buffers.bitstream.size = sizes.bitstream;

    // Compare every prefix, unknown register and single-bit payload change.
    for (uint32_t i = 0; i < fifo.count; ++i) {
        p->commands = i;
        assert(!compare_fifo(p, &buffers, words));
        p->commands = fifo.count;
        uint64_t original = words[i];
        words[i] ^= 1ull << 31;
        assert(!compare_fifo(p, &buffers, words));
        for (unsigned bit = 32; bit < 64; ++bit) {
            words[i] = original ^ (1ull << bit);
            compare_fifo(p, &buffers, words);
        }
        words[i] = original;
    }
}

int main(void) {
    check_picture(8, SLICE_I, 4, false, false, true);
    check_picture(10, SLICE_P, 4, false, true, false);
    check_picture(8, SLICE_B, 4, true, true, false);
    check_picture(10, SLICE_I, 2, true, true, false);
    printf("PASS driver/media/Rust parity for %u register plans, %u accepted and %u rejected FIFOs\n",
           registers, accepted, rejected);
}
