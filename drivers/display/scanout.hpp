#pragma once

#include <stdint.h>
#ifdef PECTIN_RUST_DISPLAY
#include "transfer.hpp"
#endif

namespace pectin::display::scanout {

struct Rect {
    int32_t x, y, width, height;

    bool fits(uint32_t columns, uint32_t rows) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_fits(*this, columns, rows);
#else
        return x >= 0 && y >= 0 && width > 0 && height > 0 &&
               uint64_t(x) + width <= columns && uint64_t(y) + height <= rows;
#endif
    }
};
static_assert(sizeof(Rect) == 16);

// Where a 26B131 swap record places a layer on the output.
inline Rect destination(const uint32_t *record, unsigned layer) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    Rect result;
    pectin_scanout_destination(record, layer, &result);
    return result;
#else
    const auto *v = record + 0x10c / 4 + layer * 4;
    return {int32_t(v[0]), int32_t(v[1]), int32_t(v[2]), int32_t(v[3])};
#endif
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

#ifdef PECTIN_RUST_DISPLAY
    Samples(uint32_t input, uint32_t output) noexcept {
        pectin_scanout_samples(input, output, this);
    }

    void advance() noexcept { pectin_scanout_advance(this); }
#else
    Samples(uint32_t input, uint32_t output) noexcept
        : index(0), step(input / output), remainder(input % output),
          denominator(output), fraction(0) {}

    void advance() noexcept {
        index += step;
        fraction += remainder;
        if (fraction >= denominator) {
            fraction -= denominator;
            ++index;
        }
    }
#endif
};

constexpr uint32_t channel(uint32_t src, uint32_t dst, uint32_t weight) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    if (!__builtin_is_constant_evaluated()) return pectin_scanout_channel(src, dst, weight);
#endif
    const uint32_t product = (dst & 255) * weight + 128;
    const uint32_t sum = (src & 255) + ((product + (product >> 8)) >> 8);
    return sum > 255 ? 255 : sum;
}

// Premultiplied BGRA source over an opaque display. Preserve the contents
// of the destination, including alpha, where the source is transparent.
constexpr uint32_t over(uint32_t src, uint32_t dst) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    if (!__builtin_is_constant_evaluated()) return pectin_scanout_over(src, dst);
#endif
    const uint32_t weight = 255 - (src >> 24);
    if (weight == 255) return dst;
    if (!weight) return src;
    return 0xff000000 | channel(src, dst, weight) |
           (channel(src >> 8, dst >> 8, weight) << 8) |
           (channel(src >> 16, dst >> 16, weight) << 16);
}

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
#ifdef PECTIN_RUST_DISPLAY
        const uint32_t bgra = pectin_scanout_bgra(rgba);
#else
        const uint32_t bgra = (rgba & 0xff00ff00) | ((rgba & 255) << 16) | ((rgba >> 16) & 255);
#endif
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
#ifdef PECTIN_RUST_DISPLAY
        if (!pixels || !image.pixels || ((uintptr_t(pixels) | uintptr_t(image.pixels)) & 3) ||
            !pectin_scanout_drawable({image.width, image.height, image.pitch}, image.bytes,
                                     {width, height, pitch}, from, to)) return false;
#else
        if (!pixels || !image.pixels || !from.fits(image.width, image.height) ||
            !to.fits(width, height) || uint64_t(image.pitch) * image.height > image.bytes ||
            uint64_t(image.width) * 4 > image.pitch || uint64_t(width) * 4 > pitch ||
            ((uintptr_t(pixels) | uintptr_t(image.pixels) | pitch | image.pitch) & 3)) return false;
#endif

        if (background && (uint32_t(to.width) != width || uint32_t(to.height) != height))
            clear(*background);

        Samples vertical(from.height, to.height);
#ifdef PECTIN_RUST_DISPLAY
        // The IOSurface may still be mapped by its owner. Rust controls
        // sampling and blending without borrowing the shared pixels.
        const RowAccess access{
            [](const uint32_t *row, uint32_t x) noexcept { return row[x]; },
            [](uint32_t *row, uint32_t x, uint32_t pixel) noexcept { row[x] = pixel; },
            opaque_row,
        };
#else
        const Samples horizontal(from.width, to.width);
#endif
        for (int y = 0; y < to.height; ++y, vertical.advance()) {
            const auto offset = uint64_t(from.y + vertical.index) * image.pitch;
            const auto *input = reinterpret_cast<const uint32_t *>(image.pixels + offset) + from.x;
            auto *output = reinterpret_cast<uint32_t *>(row(uint32_t(to.y) + y)) + to.x;
#ifdef PECTIN_RUST_DISPLAY
            pectin_scanout_draw_row(input, output, from.width, to.width, opaque, &access);
#else
            if (opaque && from.width == to.width) {
                opaque_row(output, input, to.width);
                continue;
            }
            Samples column = horizontal;
            for (int x = 0; x < to.width; x++, column.advance()) {
                const uint32_t pixel = input[column.index];
                if (opaque || (pixel >> 24) == 255) output[x] = pixel | 0xff000000;
                else if (pixel >> 24) output[x] = over(pixel, output[x]);
            }
#endif
        }
        return true;
    }
};

#ifdef PECTIN_RUST_DISPLAY
static_assert(alignof(Rect) == 4 && offsetof(Rect, width) == 8);
static_assert(sizeof(Samples) == 20 && alignof(Samples) == 4 && offsetof(Samples, fraction) == 16);
#endif

} // namespace pectin::display::scanout
