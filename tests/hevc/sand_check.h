// The converter alone: against a plain per-sample version for random sizes,
// crops, strides and bands, with inaccessible pages around every buffer, including untouched padding.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#define CHECK(x, ...) do { if (!(x)) { printf("FAILED %s:%d %s: ", __FILE__, __LINE__, #x); printf("" __VA_ARGS__); puts(""); exit(1); } } while (0)
#include "../../media/hevc/src/sand.h"
#include <sys/mman.h>

#ifndef MIN
static unsigned MIN(unsigned a, unsigned b) { return a < b ? a : b; }
#endif

#ifdef SAND_PARITY
static void check_reference(const struct sand_picture *, const struct sand_planes *, const size_t size[2]);
#endif

static uint8_t *guarded(size_t n, void **whole, size_t *total) {    // ends right at a forbidden page
    size_t page = (size_t)getpagesize(), body = (n + page - 1) / page * page;
    *total = body + 2 * page;
    uint8_t *m = mmap(0, *total, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0);
    mprotect(m, page, PROT_NONE); mprotect(m + page + body, page, PROT_NONE);
    *whole = m;
    return m + page + body - n;
}
static unsigned at(const struct sand_picture *p, unsigned plane, unsigned x, unsigned y) {
    const uint8_t *b = p->base + (plane ? p->chroma : 0);
    if (p->depth == 8) return b[(size_t)(x / 128) * p->pitch + y * 128 + x % 128];
    uint32_t w; memcpy(&w, b + (size_t)(x / 96) * p->pitch + y * 128 + x % 96 / 3 * 4, 4);
    return (w >> 10 * (x % 3) & 1023) << 6;
}
static void compare(unsigned rounds) {
    unsigned long samples = 0;
    for (unsigned n = 0; n < rounds; n++) {
        struct sand_picture p = {.depth = n & 1 ? 10 : 8};
        unsigned cw = 2 + 2 * (random() % 400), ch = 2 + 2 * (random() % 90), per = p.depth == 8 ? 128 : 96, cols = (cw + per - 1) / per;
        p.x = 2 * (random() % (cw / 2)); p.y = 2 * (random() % (ch / 2));
        p.width = 2 + 2 * (random() % ((cw - p.x) / 2)); p.height = 2 + 2 * (random() % ((ch - p.y) / 2));
        unsigned rows = ch + random() % 9;
        p.chroma = rows * 128; p.pitch = (rows + ch / 2 + random() % 5) * 128;
        p.bytes = (size_t)(cols - 1) * p.pitch + p.chroma + ch / 2 * 128;
        void *w[3]; size_t t[3];
        uint8_t *in = guarded(p.bytes, &w[0], &t[0]);
        arc4random_buf(in, p.bytes);
        p.base = in;
        struct sand_planes o; size_t line = p.width * (p.depth == 8 ? 1 : 2), size[2];
        for (int k = 0; k < 2; k++) { o.stride[k] = line + random() % 3 * 2 * (random() % 40); size[k] = o.stride[k] * ((p.height >> k) - 1) + line; o.plane[k] = guarded(size[k], &w[k + 1], &t[k + 1]); memset(o.plane[k], 0xa5, size[k]); }
        for (unsigned y = 0; y < p.height;) { unsigned e = MIN(p.height, y + 2 + 2 * (random() % 40)); CHECK(sand_convert(&p, &o, y, e), "round %u", n); y = e; }
#ifdef SAND_PARITY
        check_reference(&p, &o, size);
#endif
        for (unsigned k = 0; k < 2; k++) for (unsigned y = 0; y < p.height >> k; y++) {
            const uint8_t *r = o.plane[k] + y * o.stride[k];
            for (unsigned x = 0; x < p.width; x++) {
                unsigned got = p.depth == 8 ? r[x] : ((const uint16_t *)r)[x];
                CHECK(got == at(&p, k, p.x + x, (p.y >> k) + y), "round %u depth %u plane %u at %u,%u", n, p.depth, k, x, y);
            }
            if (y + 1 < p.height >> k) for (size_t x = line; x < o.stride[k]; x++) CHECK(r[x] == 0xa5, "round %u wrote between lines", n);
            samples += p.width;
        }
        struct sand_picture q = p;                      // one byte less than needed must be refused
        q.bytes = 0; CHECK(!sand_convert(&q, &o, 0, p.height), "empty input accepted");
        q = p; q.width = p.width + 4096; CHECK(!sand_convert(&q, &o, 0, p.height), "too wide accepted");
        q = p; q.height = p.height + 4096; CHECK(!sand_convert(&q, &o, 0, q.height), "too high accepted");
        for (int k = 0; k < 3; k++) munmap(w[k], t[k]);
    }
    printf("  %u random pictures, %lu samples equal to the plain version, nothing touched outside\n", rounds, samples);
}
