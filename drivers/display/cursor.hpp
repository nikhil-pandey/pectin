#pragma once

#include "hvs_plane.hpp"
#include "scanout.hpp"
#include "tint.hpp"

namespace pectin::display::cursor {

// 26B131 submits a BGRA cursor surface independently of the size of its
// destination in output pixels. Match the display's advertised RGB scale.
// IOMFBSupportsGPLite selects this layer, the same one as on Apple silicon.
constexpr unsigned layer = 3;
constexpr uint32_t mask = 1u << layer;
constexpr unsigned source_side = 128;
constexpr unsigned source_bytes = source_side * source_side * sizeof(uint32_t);
constexpr unsigned max_scale = 4;
constexpr unsigned bank_bytes = source_bytes;
constexpr unsigned banks = 3;

// Pack the visible rows at the same alignment as the desktop scanout.
inline unsigned row_bytes(unsigned width) noexcept {
    return pectin_scanout_row_bytes(width);
}
static_assert(source_side * sizeof(uint32_t) % 64 == 0 && source_bytes <= bank_bytes);
static_assert(hvs::desktop_lines + source_side * 4 * 4 / 128 <= hvs::port_lines);

struct Update {
    uint32_t surface;
    scanout::Rect source;
    scanout::Rect destination;

    // Called only for a complete 26B131 swap record. A missing update bit
    // preserves the last cursor, including during desktop-only flips.
    static Update read(const uint32_t *record) noexcept {
        Update result;
        pectin_scanout_cursor_read(record, &result);
        return result;
    }

    bool accepts(const scanout::Image &image, uint32_t format) const noexcept {
        return image.pixels && !(uintptr_t(image.pixels) & 3u) &&
               pectin_scanout_accepts(this, {image.width, image.height, image.pitch}, image.bytes, format);
    }
};

// The destination is already relative to this output, with the click
// offset applied by macOS. Transparent pixels count towards its bounds.
// Compare in cached RAM. Position and image can change independently and
// QuartzCore can reuse the same IOSurface for successive images.
struct Snapshot {
    uint32_t *pixels{};
    scanout::Rect rect{};
    int32_t width{}, height{};

    enum Change { unchanged, geometry, bitmap };

    Change refresh(const Update &update, const scanout::Image &image) noexcept {
        const auto &source = update.source;
        const auto &destination = update.destination;
        const auto previous = rect;
        const int32_t old_width = width, old_height = height;
        bool changed = false;
        width = source.width;
        height = source.height;
        rect = destination;
        auto *dst = pixels;
        for (int y = 0; y < height; ++y) {
            const auto *row = reinterpret_cast<const uint32_t *>(
                image.pixels + (uint64_t(source.y) + y) * image.pitch) + source.x;
            for (int x = 0; x < width; ++x) {
                const uint32_t pixel = row[x];
                if (dst[x] != pixel) {
                    dst[x] = pixel;
                    changed = true;
                }
            }
            dst += source_side;
        }
        return Change(pectin_scanout_change(&update, previous, old_width, old_height, changed));
    }

    // `white`: nits of the desktop's white on an HDR output, 0 on an SDR one
    void upload(volatile uint32_t *dst, uint32_t white, const tint::Light &tint = {}) const noexcept {
        const unsigned stride = row_bytes(width) / sizeof(uint32_t);
        for (int y = 0; y < height; ++y, dst += stride)
            for (int x = 0; x < width; ++x) {
                const uint32_t pixel = pixels[y * source_side + x];
                dst[x] = pectin_scanout_cursor_pixel(pixel, white, &tint);
            }
    }
};

struct Plane : hvs::Plane {
    Plane(const Snapshot &image, uint32_t width, uint32_t height, uint64_t address,
          uint32_t control, unsigned port, unsigned filter_address) noexcept {
        pectin_scanout_cursor_plane(this, image.rect, {0, 0, image.width, image.height},
                                    {width, height, port, filter_address}, address, control);
    }
};

// A desktop-only flip may reuse the image from an earlier display list.
// Keep track of which image the live and pending lists still reference.
struct Storage {
    unsigned images[banks]{};
    unsigned current{};

    unsigned available(unsigned live, unsigned pending) const noexcept {
        return pectin_scanout_available(images, live, pending);
    }
};

static_assert(sizeof(Update) == 36 && alignof(Update) == 4 && offsetof(Update, destination) == 20);

} // namespace pectin::display::cursor
