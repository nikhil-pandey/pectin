#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t *base;
    size_t pitch, length, width, height, format;
} PectinBitmap;

typedef struct {
    const uint8_t *base;
    size_t pitch, length;
} PectinCoverage;

typedef struct { size_t x, y, width, height; } PectinLayer;
typedef struct { size_t left, top, right, bottom; } PectinClip;

_Static_assert(sizeof(PectinClip) == 32 && _Alignof(PectinClip) == 8 &&
               offsetof(PectinClip, left) == 0 && offsetof(PectinClip, top) == 8 &&
               offsetof(PectinClip, right) == 16 && offsetof(PectinClip, bottom) == 24, "Bitmap clip");

// Keep mappings alive for the synchronous call. Supply initialized samples
// and coverage, writable destinations and initialized backgrounds for blending.
bool pectin_metal_bitmap_bounds(PectinBitmap *image);
void pectin_metal_rgb_row(uint8_t *output, PectinBitmap src, PectinCoverage alpha,
                          size_t width, size_t height, size_t row);
void pectin_metal_fill(PectinBitmap dst, PectinLayer area, uint32_t value, bool blend);
void pectin_metal_composite(PectinBitmap dst, PectinBitmap src, PectinCoverage alpha,
                            PectinLayer layer, PectinClip clip, bool blend);
