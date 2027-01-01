#pragma once

// Included after the shared bitmap, coverage, layer and clip declarations.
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

static inline bool pectin_bitmap_bounds(PectinBitmap *image) {
    return pectin_metal_bitmap_bounds(image);
}

static inline void pectin_rgb_row(uint8_t *output, PectinBitmap src, PectinCoverage alpha,
                                  size_t width, size_t height, size_t row) {
    pectin_metal_rgb_row(output, src, alpha, width, height, row);
}

static inline void pectin_fill(PectinBitmap dst, PectinLayer area, uint32_t value, bool blend) {
    pectin_metal_fill(dst, area, value, blend);
}

static inline void pectin_blit(PectinBitmap dst, PectinBitmap src, PectinCoverage alpha,
                               PectinLayer layer, PectinClip clip, bool blend) {
    pectin_metal_composite(dst, src, alpha, layer, clip, blend);
}

#ifdef PECTIN_METAL_PIXEL_COMPARISON
typedef struct {
    size_t first, second;
    unsigned fraction;
} PectinSample;
_Static_assert(sizeof(PectinSample) == 24 && _Alignof(PectinSample) == 8 &&
               offsetof(PectinSample, first) == 0 && offsetof(PectinSample, second) == 8 &&
               offsetof(PectinSample, fraction) == 16, "Bitmap sample pair");
const uint8_t *pectin_coverage_row(PectinCoverage alpha, size_t y, size_t end);
PectinSample pectin_sample_pair(uint64_t center, size_t limit);
uint32_t pectin_over(uint32_t src, uint32_t dst);
#endif
