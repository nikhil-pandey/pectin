#pragma once

#include <stdint.h>
#include "transfer.hpp"

namespace pectin::display::scanout {

struct Rect {
    int32_t x, y, width, height;
};
static_assert(sizeof(Rect) == 16);

// Where a 26B131 swap record places a layer on the output.
inline Rect destination(const uint32_t *record, unsigned layer) noexcept {
    Rect result;
    pectin_scanout_destination(record, layer, &result);
    return result;
}

struct Image {
    const uint8_t *pixels;
    uint32_t width, height, pitch;
    uint64_t bytes;
};

struct Canvas {
    uint8_t *pixels;
    uint32_t width, height, pitch;
};

struct SoftwarePlane {
    uint32_t slot, surface;
    Rect crop, destination;
};

struct SoftwareFrame {
    SoftwarePlane planes[3];
    uint32_t count, background;
    bool painted;
};

static_assert(alignof(Rect) == 4 && offsetof(Rect, width) == 8);
static_assert(sizeof(Image) == 32 && alignof(Image) == 8 && offsetof(Image, bytes) == 24);
static_assert(offsetof(Image, width) == 8 && offsetof(Image, height) == 12 && offsetof(Image, pitch) == 16);
static_assert(sizeof(Canvas) == 24 && alignof(Canvas) == 8 && offsetof(Canvas, width) == 8);
static_assert(offsetof(Canvas, height) == 12 && offsetof(Canvas, pitch) == 16);
static_assert(sizeof(SoftwarePlane) == 40 && alignof(SoftwarePlane) == 4);
static_assert(offsetof(SoftwarePlane, crop) == 8 && offsetof(SoftwarePlane, destination) == 24);
static_assert(sizeof(SoftwareFrame) == 132 && alignof(SoftwareFrame) == 4);
static_assert(offsetof(SoftwareFrame, count) == 120 && offsetof(SoftwareFrame, background) == 124);
static_assert(offsetof(SoftwareFrame, painted) == 128);

// The IOSurface and framebuffer may still be mapped by their owners.
// Rust selects bounded spans and the native access width for each row.
template<class Word>
inline constexpr void copy_opaque(Word *dst, const Word *src, uint32_t count, Word alpha) noexcept {
    for (uint32_t i = 0; i < count; ++i) dst[i] = src[i] | alpha;
}

template<class Word>
inline void clear_row(volatile Word *dst, uint32_t count, Word pixel) noexcept {
    for (uint32_t i = 0; i < count; ++i) dst[i] = pixel;
}

inline constexpr RowAccess rows{
    [](const uint32_t *word) noexcept { return *word; },
    [](uint32_t *word, uint32_t pixel) noexcept { *word = pixel; },
    copy_opaque<uint32_t>, copy_opaque<uint64_t>, clear_row<uint32_t>, clear_row<uint64_t>,
};

// The Rust workload checks every destination pixel. Check the actual native
// row callbacks against its boot markers at both transfer widths.
static_assert([] {
    constexpr uint32_t pixel = 0xff123456;
    constexpr uint64_t pair = 0xffabcdef'ff000000ULL;
    uint32_t single{};
    uint64_t aligned{};
    rows.copy32(&single, &pixel, 1, 0xff000000);
    rows.copy64(&aligned, &pair, 1, 0xff000000'ff000000ULL);
    return single == 0xff123456 && aligned == 0xffabcdef'ff000000ULL;
}());

} // namespace pectin::display::scanout
