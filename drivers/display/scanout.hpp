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

// The source index for destination pixel i is floor(i * input / output).
// Advance the quotient and carry the fractional part without dividing in
// the pixel loop. Rect extents are positive signed 32-bit values.
struct Samples {
    uint32_t index, step, remainder, denominator, fraction;

    Samples(uint32_t input, uint32_t output) noexcept {
        pectin_scanout_samples(input, output, this);
    }

    void advance() noexcept { pectin_scanout_advance(this); }
};

inline void opaque_row(uint32_t *dst, const uint32_t *src, unsigned width) noexcept {
    if (((uintptr_t(dst) | uintptr_t(src)) & 7) == 0) {
        auto *out = reinterpret_cast<uint64_t *>(dst);
        const auto *in = reinterpret_cast<const uint64_t *>(src);
        for (unsigned i = 0; i < width / 2; i++)
            out[i] = in[i] | 0xff000000ff000000ULL;
        if (!(width & 1)) return;
        src += width - 1;
        dst += width - 1;
        width = 1;
    }
    for (unsigned i = 0; i < width; i++) dst[i] = src[i] | 0xff000000;
}

struct Canvas {
    uint8_t *pixels;
    uint32_t width, height, pitch;

    uint8_t *row(uint32_t y) const noexcept { return pixels + uint64_t(y) * pitch; }

    void clear(uint32_t rgba) const noexcept {
        if (!pixels) return;
        const uint32_t bgra = pectin_scanout_bgra(rgba);
        const uint64_t pair = bgra * 0x100000001ULL;
        // The display clear writes complete pairs only, leaving an odd last pixel alone.
        for (unsigned y = 0; y < height; y++) {
            if (uintptr_t(row(y)) & 7) {
                auto *out = reinterpret_cast<volatile uint32_t *>(row(y));
                for (unsigned i = 0; i < (width & ~1u); i++) out[i] = bgra;
            } else {
                auto *out = reinterpret_cast<volatile uint64_t *>(row(y));
                for (unsigned i = 0; i < width / 2; i++) out[i] = pair;
            }
        }
    }

    bool draw(Image image, Rect from, Rect to, bool opaque,
              const uint32_t *background = nullptr) const noexcept {
        if (!pixels || !image.pixels || ((uintptr_t(pixels) | uintptr_t(image.pixels)) & 3) ||
            !pectin_scanout_drawable({image.width, image.height, image.pitch}, image.bytes,
                                     {width, height, pitch}, from, to)) return false;

        if (background && (uint32_t(to.width) != width || uint32_t(to.height) != height))
            clear(*background);

        Samples vertical(from.height, to.height);
        // The IOSurface may still be mapped by its owner. Rust controls
        // sampling and blending without borrowing the shared pixels.
        const RowAccess access{
            [](const uint32_t *row, uint32_t x) noexcept { return row[x]; },
            [](uint32_t *row, uint32_t x, uint32_t pixel) noexcept { row[x] = pixel; },
            opaque_row,
        };
        for (int y = 0; y < to.height; ++y, vertical.advance()) {
            const auto offset = uint64_t(from.y + vertical.index) * image.pitch;
            const auto *input = reinterpret_cast<const uint32_t *>(image.pixels + offset) + from.x;
            auto *output = reinterpret_cast<uint32_t *>(row(uint32_t(to.y) + y)) + to.x;
            pectin_scanout_draw_row(input, output, from.width, to.width, opaque, &access);
        }
        return true;
    }
};

static_assert(alignof(Rect) == 4 && offsetof(Rect, width) == 8);
static_assert(sizeof(Samples) == 20 && alignof(Samples) == 4 && offsetof(Samples, fraction) == 16);

} // namespace pectin::display::scanout
