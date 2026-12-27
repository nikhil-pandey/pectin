// Run the C and Rust implementations with separate allocations and references.
#include "../../media/hevc/src/kept.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct kept *reference_kept_new(const uint8_t *, size_t, unsigned);
struct kept *reference_kept_retain(struct kept *);
void reference_kept_release(struct kept *);
unsigned reference_kept_set_id(const uint8_t *, size_t);
bool reference_kept_sets_add(struct kept_sets **, const uint8_t *, size_t);
void reference_kept_sets_release(struct kept_sets *);
int reference_kept_next(const struct kept *, size_t *, const uint8_t **, size_t *);
void reference_kept_add(struct kept_list *, struct kept *);
void reference_kept_clear(struct kept_list *);
void reference_kept_lose(struct kept_list *);

static unsigned samples;

static void compare_sample(const uint8_t *data, size_t size, unsigned length) {
    struct kept *c = reference_kept_new(data, size, length);
    struct kept *rust = kept_new(data, size, length);
    assert(c && rust);
    assert(c->refs == rust->refs && c->refs == 1);
    assert(c->kind == rust->kind && c->broken == rust->broken);
    assert(c->disposable == rust->disposable && c->temporal == rust->temporal && c->joins == rust->joins);
    assert(rust->length == length && rust->size == size && !memcmp(rust->data, data, size));
    assert(!rust->next && !rust->number && !rust->reset && !rust->sets && !rust->given);
    assert(!rust->width && !rust->height && !rust->depth && !rust->full_range && !rust->left && !rust->top);
    assert(!rust->done && !rust->status && !rust->image && !rust->later);
    size_t at_c = 0, at_rust = 0;
    for (;;) {
        const uint8_t *nal_c = NULL, *nal_rust = NULL;
        size_t size_c = SIZE_MAX, size_rust = SIZE_MAX;
        int result = reference_kept_next(c, &at_c, &nal_c, &size_c);
        assert(result == kept_next(rust, &at_rust, &nal_rust, &size_rust));
        assert(at_c == at_rust && size_c == size_rust);
        if (result <= 0) {
            assert(!nal_c && !nal_rust && size_rust == SIZE_MAX);
            break;
        }
        assert(nal_c - c->data == nal_rust - rust->data);
        assert(!memcmp(nal_c, nal_rust, size_rust));
    }
    reference_kept_release(c);
    kept_release(rust);
    ++samples;
}

static void check_samples(void) {
    for (unsigned length = 1; length <= 4; length *= 2) {
        for (unsigned type = 0; type < 64; ++type) {
            for (unsigned layer = 0; layer < 16; ++layer) {
                uint8_t data[12] = {0};
                data[length - 1] = 2;
                data[length] = (type << 1) | (layer >> 3);
                data[length + 1] = layer;
                data[2 * length + 1] = 2;
                data[2 * length + 2] = 38; // A second VCL must not supersede the first.
                data[2 * length + 3] = 1;
                for (size_t size = 0; size <= 2 * length + 4; ++size)
                    compare_sample(data, size, length);
            }
        }
    }
    const uint8_t zero[] = {0}, short_nal[] = {1, 7}, other_layer[] = {2, 38, 9};
    compare_sample(zero, sizeof zero, 1);
    compare_sample(short_nal, sizeof short_nal, 1);
    compare_sample(other_layer, sizeof other_layer, 1);
}

struct snapshots {
    struct kept_sets *c, *rust;
};

static void retain_sets(struct snapshots s) {
    if (!s.c) return;
    atomic_fetch_add(&s.c->refs, 1);
    atomic_fetch_add(&s.rust->refs, 1);
}

static void release_sets(struct snapshots s) {
    reference_kept_sets_release(s.c);
    kept_sets_release(s.rust);
}

static void compare_sets(struct snapshots s) {
    assert(!!s.c == !!s.rust);
    if (!s.c) return;
    assert(s.c->refs == s.rust->refs && s.c->count == s.rust->count && s.c->layers == s.rust->layers);
    size_t offset = 0;
    for (unsigned i = 0; i < s.c->count; ++i) {
        assert(s.c->key[i] == s.rust->key[i] && s.c->size[i] == s.rust->size[i]);
        assert(s.rust->nal[i] == s.rust->data + offset);
        assert(!memcmp(s.c->nal[i], s.rust->nal[i], s.c->size[i]));
        offset += s.c->size[i];
    }
}

static bool update(struct snapshots *sets, const uint8_t *nal, size_t size) {
    assert(reference_kept_set_id(nal, size) == kept_set_id(nal, size));
    struct snapshots old = *sets;
    retain_sets(old);
    bool accepted = reference_kept_sets_add(&sets->c, nal, size);
    assert(accepted == kept_sets_add(&sets->rust, nal, size));
    assert((old.c == sets->c) == (old.rust == sets->rust));
    compare_sets(old);
    compare_sets(*sets);
    release_sets(old);
    return accepted;
}

static void check_sets(void) {
    struct snapshots sets = {0};
    uint8_t sps[112] = {66, 1, 0, 0, 0, 3, 1};
    for (size_t i = 7; i < sizeof sps; ++i) sps[i] = (uint8_t)(i * 37);
    for (unsigned layers = 0; layers < 8; ++layers) {
        sps[2] = layers << 1;
        for (size_t size = 0; size <= sizeof sps; ++size) assert(update(&sets, sps, size));
    }
    assert(sets.c->layers == 8);
    const uint8_t vps[] = {64, 1, 0x80}, ignored[] = {78, 1, 0x80};
    assert(update(&sets, vps, sizeof vps));
    assert(update(&sets, ignored, sizeof ignored));
    release_sets(sets);
    sets = (struct snapshots){0};
    // Fill out of order with distinct Exp-Golomb PPS identifiers, then replace
    // one in place at capacity and reject a new key without changing the slot.
    for (unsigned n = 0; n < KEPT_SETS + 1; ++n) {
        unsigned id = n == KEPT_SETS ? n : KEPT_SETS - n - 1;
        unsigned zeros = 0;
        for (unsigned v = id + 1; v > 1; v >>= 1) ++zeros;
        unsigned code = (id + 1) << (15 - 2 * zeros);
        uint8_t pps[] = {68, 1, code >> 8, code, 0};
        assert(kept_set_id(pps, sizeof pps) == id);
        assert(update(&sets, pps, sizeof pps) == (n < KEPT_SETS));
    }
    uint8_t replacement[] = {68, 1, 0x80, 0, 1};
    assert(update(&sets, replacement, sizeof replacement));
    assert(update(&sets, replacement, sizeof replacement));
    release_sets(sets);
}

struct history {
    struct kept_list c, rust;
    struct snapshots sets;
    unsigned added, released_c, released_rust;
};

static void compare_history(const struct history *h) {
    assert(h->c.bytes == h->rust.bytes && h->c.lost == h->rust.lost);
    assert(h->released_c == h->released_rust);
    compare_sets(h->sets);
    const struct kept *c = h->c.first, *rust = h->rust.first;
    unsigned count = 0;
    while (c || rust) {
        assert(c && rust && c->number == rust->number && c->refs == rust->refs);
        assert((h->c.cra == c) == (h->rust.cra == rust));
        assert((h->c.last == c) == (h->rust.last == rust));
        c = c->next;
        rust = rust->next;
        ++count;
    }
    assert(!!h->c.cra == !!h->rust.cra && !!h->c.last == !!h->rust.last);
    assert(h->added == count + h->released_rust);
    assert(h->sets.rust->refs == count + 1);
}

static void add(struct history *h, unsigned type, bool reset, size_t size) {
    uint8_t *data = calloc(1, size);
    assert(data && size >= 6);
    for (unsigned byte = 0; byte < 4; ++byte) data[3 - byte] = (size - 4) >> (8 * byte);
    data[4] = type << 1;
    data[5] = 1;
    struct kept *c = reference_kept_new(data, size, 4);
    struct kept *rust = kept_new(data, size, 4);
    free(data);
    assert(c && rust);
    c->number = rust->number = ++h->added;
    c->reset = rust->reset = reset;
    c->image = &h->released_c;
    rust->image = &h->released_rust;
    retain_sets(h->sets);
    c->sets = h->sets.c;
    rust->sets = h->sets.rust;
    // Simulate the outstanding block reference while the engine transfers its own.
    reference_kept_add(&h->c, reference_kept_retain(c));
    kept_add(&h->rust, kept_retain(rust));
    assert(c->refs == rust->refs);
    reference_kept_release(c);
    kept_release(rust);
    compare_history(h);
}

static void check_history(void) {
    struct history h = {0};
    const uint8_t vps[] = {64, 1, 0x10};
    assert(update(&h.sets, vps, sizeof vps));
    const unsigned types[] = {1, 32, 19, 0, 21, 6, 8, 1, 21, 21, 7, 19, 0};
    for (unsigned i = 0; i < sizeof types / sizeof *types; ++i) add(&h, types[i], false, 6);
    add(&h, 0, true, 6);
    add(&h, 21, true, 6);
    reference_kept_lose(&h.c);
    kept_lose(&h.rust);
    compare_history(&h);
    add(&h, 1, false, 6);
    add(&h, 19, false, 6);
    add(&h, 21, false, 6);
    // Over the limit before dropping the preceding IDR, exactly at it afterward.
    add(&h, 8, false, KEPT_LIMIT - 2 * sizeof(struct kept) - 6);
    assert(h.rust.bytes == KEPT_LIMIT);
    add(&h, 0, false, 6);
    assert(h.rust.lost);
    add(&h, 21, false, 6);
    reference_kept_clear(&h.c);
    kept_clear(&h.rust);
    compare_history(&h);
    release_sets(h.sets);
}

int main(void) {
    check_samples();
    check_sets();
    check_history();
    printf("PASS C/Rust replay parity for %u samples, parameter sets, ownership and history limits\n", samples);
    return 0;
}
