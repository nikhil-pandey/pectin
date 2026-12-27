// Exercise hevcfe.h with the C and Rust implementations side by side.
// Compare fields individually so native structure padding never participates.
#include "../../media/hevc/lib/hevcfe.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

const char *reference_status_text(enum hfe_status);
enum hfe_status reference_init(struct hfe_decoder *, const struct hfe_config *);
enum hfe_status reference_nal(struct hfe_decoder *, const uint8_t *, size_t, uint64_t, struct hfe_fifo *);
bool reference_starts_picture(const uint8_t *, size_t);
enum hfe_status reference_finish(struct hfe_decoder *, struct hfe_fifo *, struct hfe_picture *);
bool reference_next_output(struct hfe_decoder *, struct hfe_output *);
enum hfe_status reference_release(struct hfe_decoder *, uint32_t);
void reference_flush(struct hfe_decoder *);
void reference_resync(struct hfe_decoder *);
const struct hfe_sps *reference_active_sps(const struct hfe_decoder *);

// Synthetic 256x128 Main and Main 10 headers with 8x4 CTBs, one reordered
// frame, VUI timing and default scaling matrices in the 10-bit sequence.
// The slices have dummy payloads ending in escaped cabac_zero_words. No
// hardware consumes them. The P and B headers enable weighted prediction.
static const uint8_t vps[] = {
    0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x00, 0x03, 0x00, 0x00, 0x78, 0x91, 0x40, 0x90
};
static const uint8_t sps8[] = {
    0x42, 0x01, 0x01, 0x01, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x00, 0x78, 0xa0, 0x08, 0x08, 0x08, 0x16, 0x59, 0x16, 0xe4, 0x21, 0x1a, 0xe6, 0xe0, 0x20,
    0x20, 0x20, 0x80, 0x00, 0x01, 0xf4, 0x80, 0x00, 0x3a, 0x98, 0x04
};
static const uint8_t sps10[] = {
    0x42, 0x01, 0x01, 0x02, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x00, 0x78, 0xa0, 0x08, 0x08, 0x08, 0x13, 0x65, 0x91, 0x6e, 0x42, 0x12, 0xd7, 0x37, 0x01,
    0x01, 0x01, 0x04, 0x00, 0x00, 0x0f, 0xa4, 0x00, 0x01, 0xd4, 0xc0, 0x20
};
static const uint8_t pps[] = {0x44, 0x01, 0xe1, 0xf1, 0xb0, 0x32};
static const uint8_t tiles[] = {0x44, 0x01, 0xe1, 0xf1, 0xb4, 0x96, 0x32};
static const uint8_t wpp[] = {0x44, 0x01, 0xe1, 0xf1, 0xb2, 0x32};
static const uint8_t idr[] = {0x26, 0x01, 0xaf, 0xc0, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03, 0x00, 0x00};
static const uint8_t start[] = {0x26, 0x01, 0xaf, 0xe0, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03, 0x00, 0x00};
static const uint8_t tile[] = {0x26, 0x01, 0x32, 0x60, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03, 0x00, 0x00};
static const uint8_t wave[] = {0x26, 0x01, 0x34, 0x60, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03, 0x00, 0x00};
static const uint8_t pframe[] = {
    0x02, 0x01, 0xd0, 0x11, 0x57, 0xab, 0xa7, 0xa7, 0x70, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03, 0x00, 0x00
};
static const uint8_t bframe[] = {
    0x02, 0x01, 0xe0, 0x24, 0xbf, 0x8c, 0xba, 0x7a, 0x65, 0xc0, 0xab, 0x89, 0x80, 0x00, 0x00, 0x03,
    0x00, 0x00
};

static struct hfe_decoder native, rust;
static uint64_t expected[2048], actual[2048];
static struct hfe_fifo c_fifo = {expected, 2048, 0}, rust_fifo = {actual, 2048, 0};
static unsigned pictures, commands, outputs;

#define SAME(field) assert(a->field == b->field)
#define ARRAY(field) assert(!memcmp(a->field, b->field, sizeof a->field))

static void check_vui(const struct hfe_vui *a, const struct hfe_vui *b) {
    SAME(sar_width); SAME(sar_height); SAME(aspect_idc); SAME(video_format); SAME(full_range);
    SAME(primaries); SAME(transfer); SAME(matrix); SAME(chroma_loc_top); SAME(chroma_loc_bottom);
    SAME(field_seq); SAME(has_timing); SAME(tick); SAME(time_scale); ARRAY(window);
}

static void check_picture(const struct hfe_picture *a, const struct hfe_picture *b) {
    SAME(serial); SAME(poc); SAME(slot); SAME(shown); SAME(irap); SAME(write_motion); SAME(has_collocated);
    SAME(collocated); SAME(ref_count); ARRAY(ref_slot); ARRAY(ref_poc); SAME(ref_long); SAME(segments);
    SAME(commands); SAME(config2); SAME(width); SAME(height); SAME(ctb_rows); SAME(depth); SAME(log2_ctb);
}

static void check_state(void) {
    const struct hfe_decoder *a = &native, *b = &rust;
    SAME(config.slots); SAME(config.max_level_idc); SAME(generation); SAME(need_irap); SAME(sequence_start);
    SAME(skip_rasl); SAME(active_sps); SAME(active_generation); SAME(prev_tid0_poc); SAME(serial);
    SAME(output_head); SAME(output_count); SAME(busy); SAME(fifo_count); ARRAY(col_bd); ARRAY(row_bd);
    SAME(vps[0].valid); SAME(sps[0].valid); SAME(pps[0].valid); SAME(sps[0].generation);
    SAME(sps[0].width); SAME(sps[0].height); SAME(sps[0].depth_luma); SAME(sps[0].max_dpb);
    SAME(pps[0].sps_id); SAME(pps[0].tiles); SAME(pps[0].wavefront);
    check_vui(&a->sps[0].vui, &b->sps[0].vui);
    for (unsigned i = 0; i < HFE_MAX_SLOTS; ++i) {
        SAME(dpb[i].used); SAME(dpb[i].reference); SAME(dpb[i].wanted); SAME(dpb[i].held);
        SAME(dpb[i].motion); SAME(dpb[i].latency); SAME(dpb[i].poc); SAME(dpb[i].serial);
    }
    check_picture(&a->picture, &b->picture);
    assert(reference_active_sps(a) == (a->active_generation ? &a->sps[a->active_sps] : NULL));
    assert(hfe_active_sps(b) == (a->active_generation ? &b->sps[a->active_sps] : NULL));
    assert(c_fifo.count == rust_fifo.count);
    size_t written = c_fifo.count < c_fifo.capacity ? c_fifo.count : c_fifo.capacity;
    assert(!memcmp(expected, actual, written * sizeof *actual));
}

static void init(unsigned slots) {
    struct hfe_config config = {.slots = slots};
    assert(reference_init(&native, &config) == HFE_OK);
    assert(hfe_init(&rust, &config) == HFE_OK);
    c_fifo.count = rust_fifo.count = 0;
    check_state();
}

static enum hfe_status feed(const uint8_t *data, size_t size) {
    assert(reference_starts_picture(data, size) == hfe_starts_picture(data, size));
    const bool slice = size && data[0] < 64;
    const uint64_t iova = slice ? 0x1003f : 0;
    enum hfe_status result = reference_nal(&native, data, size, iova, slice ? &c_fifo : NULL);
    assert(hfe_nal(&rust, data, size, iova, slice ? &rust_fifo : NULL) == result);
    check_state();
    return result;
}
#define FEED(nal, result) assert(feed(nal, sizeof nal) == result)

static void finish(enum hfe_status result) {
    struct hfe_picture a, b;
    assert(reference_finish(&native, &c_fifo, &a) == result);
    assert(hfe_finish(&rust, &rust_fifo, &b) == result);
    check_state();
    if (result == HFE_OK) {
        check_picture(&a, &b);
        ++pictures;
        commands += a.commands;
    }
    c_fifo.count = rust_fifo.count = 0;
}

static void drain(void) {
    for (;;) {
        struct hfe_output left, right;
        const struct hfe_output *a = &left, *b = &right;
        bool ready = reference_next_output(&native, &left);
        assert(hfe_next_output(&rust, &right) == ready);
        check_state();
        if (!ready) return;
        SAME(serial); SAME(poc); SAME(slot); ARRAY(crop); SAME(width); SAME(height); SAME(depth);
        check_vui(&a->vui, &b->vui);
        assert(reference_release(&native, a->slot) == HFE_OK);
        assert(hfe_release(&rust, b->slot) == HFE_OK);
        check_state();
        ++outputs;
    }
}

static void flush(void) {
    reference_flush(&native);
    hfe_flush(&rust);
    check_state();
    drain();
}

int main(void) {
    for (unsigned i = 0; i <= HFE_STATUS_COUNT; ++i)
        assert(!strcmp(reference_status_text(i), hfe_status_text(i)));

    init(4);
    FEED(idr, HFE_E_NO_PARAMETER_SET);
    FEED(vps, HFE_OK);
    FEED(sps8, HFE_OK);
    FEED(pps, HFE_OK);
    FEED(pframe, HFE_E_NEED_IRAP);
    FEED(idr, HFE_OK);
    FEED(sps8, HFE_E_STATE);
    finish(HFE_OK);
    FEED(sps8, HFE_OK);
    FEED(pframe, HFE_OK);
    finish(HFE_OK);
    drain();
    FEED(bframe, HFE_OK);
    finish(HFE_OK);
    FEED(sps10, HFE_OK);
    drain();
    FEED(pframe, HFE_E_PARAMETER_CHANGE);
    FEED(tiles, HFE_OK);
    FEED(start, HFE_OK);
    FEED(tile, HFE_OK);
    finish(HFE_OK);
    FEED(wpp, HFE_OK);
    FEED(start, HFE_OK);
    FEED(wave, HFE_OK);
    finish(HFE_OK);
    flush();

    // E_NO_SLOT makes prior output available. Hand it back and retry.
    init(1);
    FEED(sps8, HFE_OK);
    FEED(pps, HFE_OK);
    FEED(idr, HFE_OK);
    finish(HFE_OK);
    FEED(idr, HFE_E_NO_SLOT);
    drain();
    FEED(idr, HFE_OK);
    finish(HFE_OK);
    flush();

    // Compare truncated NALs and both FIFO overflow paths.
    for (size_t n = 0; n < sizeof sps8; ++n) feed(sps8, n);
    FEED(sps8, HFE_OK);
    for (size_t n = 0; n < sizeof idr; ++n) {
        feed(idr, n);
        reference_resync(&native);
        hfe_resync(&rust);
        c_fifo.count = rust_fifo.count = 0;
        check_state();
    }
    c_fifo.capacity = rust_fifo.capacity = 1;
    FEED(idr, HFE_E_FIFO_FULL);
    c_fifo.count = rust_fifo.count = 0;
    c_fifo.capacity = rust_fifo.capacity = 2048;
    FEED(idr, HFE_OK);
    c_fifo.capacity = rust_fifo.capacity = c_fifo.count;
    finish(HFE_E_FIFO_FULL);
    printf("HEVC decoder matched on %u pictures, %u commands and %u outputs\n", pictures, commands, outputs);
    return 0;
}
