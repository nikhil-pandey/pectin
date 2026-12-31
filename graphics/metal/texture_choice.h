#pragma once
#include "layer.h"

#ifdef PECTIN_METAL_RENDER_REFERENCE
// The non-black sample count drives desktop placement and diagnostics.
// Retain the extra right-edge sample used for icons on large displays.
static inline size_t pectin_sample_content(PectinBitmap image, PectinCoverage alpha) {
    if (!pectin_bitmap_bounds(&image)) return 0;
    const size_t stepX = image.width < 24 ? 1 : image.width / 24;
    const size_t stepY = image.height < 24 ? 1 : image.height / 24;
    size_t lit = 0;
    for (size_t y = 0; y < image.height; y += stepY) {
        const uint8_t *color = image.base + y * image.pitch;
        const uint8_t *mask = pectin_coverage_row(alpha, y, image.width);
        for (size_t x = 0; x < image.width; x += stepX)
            lit += (pectin_read_alpha(color, mask, x, image.format) & 0xffffff) != 0;
        if (image.width >= 1024)
            lit += (pectin_read_alpha(color, mask, image.width - 64, image.format) & 0xffffff) != 0;
    }
    return lit;
}
#endif

// QuartzCore binds its main color attachment to fragment slot 3. Other
// fragment slots compete by area with a bias for IOSurface-backed data.
// The 32x32 BGRA noise table is only excluded from fragment slots.
typedef enum {
    PECTIN_PRIMARY, PECTIN_FRAGMENT, PECTIN_REFERENCED, PECTIN_VERTEX
} PectinBindingKind;

typedef struct {
    void *chosen, *empty;
    size_t samples;
    uint64_t score;
    const char *label;
} PectinChoice;

#ifndef PECTIN_METAL_RENDER_REFERENCE
#include "../../crates/graphics-metal/native/texture_choice.h"

static inline size_t pectin_sample_content(PectinBitmap image, PectinCoverage alpha) {
    return pectin_metal_sample_content(image, alpha, pectin_bpp(image.format));
}

static inline bool pectin_layer_candidate(PectinBindingKind kind, size_t width, size_t height,
                                          size_t format, bool surface) {
    return pectin_metal_layer_candidate(kind, width, height, format, surface);
}

static inline bool pectin_consider(PectinChoice *best, PectinBindingKind kind, void *token,
                                   size_t samples, uint64_t area, bool surface) {
    return pectin_metal_consider(best, kind, token, samples, area, surface);
}
#else
static inline bool pectin_layer_candidate(PectinBindingKind kind, size_t width, size_t height,
                                          size_t format, bool surface) {
    if (width < 2 || height < 2) return false;
    bool dither = !surface && width == 32 && height == 32 && format == 80;
    return !dither || (kind != PECTIN_PRIMARY && kind != PECTIN_FRAGMENT);
}

// Return true when this group can stop looking. A black direct binding
// remains usable only when every other search yields no content.
static inline bool pectin_consider(PectinChoice *best, PectinBindingKind kind, void *token,
                                   size_t samples, uint64_t area, bool surface) {
    if (!samples) {
        if (!best->empty) best->empty = token;
        return false;
    }
    static const char *const labels[] = {"ftex3", "ftex", "used", "vtex"};
    const uint64_t score = area + ((uint64_t)surface << 40);
    if (kind == PECTIN_FRAGMENT && score <= best->score) return false;
    best->chosen = token;
    best->label = labels[kind];
    best->samples = samples;
    best->score = score;
    return kind != PECTIN_FRAGMENT;
}
#endif
