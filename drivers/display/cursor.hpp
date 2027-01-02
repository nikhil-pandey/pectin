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
static_assert(banks * bank_bytes == 192 * 1024 && source_bytes == 65536);
static_assert(0x9c + 4 * (layer + 1) == 0xac && 0x10c + 16 * (layer + 1) == 0x14c);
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
struct Shape {
    scanout::Rect rect{};
    int32_t width{}, height{};
};
static_assert(sizeof(Shape) == 24 && alignof(Shape) == 4);
static_assert(offsetof(Shape, width) == 16 && offsetof(Shape, height) == 20);

struct Snapshot {
    uint32_t *pixels{};
    Shape shape{};

    enum Change { unchanged, geometry, bitmap };

    Change refresh(const Update &update, const scanout::Image &image) noexcept {
        // The submitting task may still map this IOSurface. Read only the
        // accepted rectangle and keep the shared bytes out of Rust borrows.
        return Change(pectin_scanout_cursor_refresh(&shape, pixels, &update, image.pixels, image.pitch,
            [](const uint8_t *base, uint64_t offset) noexcept {
                return *reinterpret_cast<const uint32_t *>(base + offset);
            }));
    }

    // White is the desktop white in nits, or zero for SDR.
    void upload(volatile uint32_t *dst, uint32_t white, const tint::Light &tint) const noexcept {
        pectin_scanout_cursor_upload(&shape, pixels, dst, white, &tint);
    }
};
static_assert(sizeof(Snapshot) == 32 && alignof(Snapshot) == 8 && offsetof(Snapshot, shape) == 8);
static_assert(Snapshot::unchanged == 0 && Snapshot::geometry == 1 && Snapshot::bitmap == 2);

struct Plane : hvs::Plane {
    Plane(const Snapshot &image, uint32_t width, uint32_t height, uint64_t address,
          uint32_t control, unsigned port, unsigned filter_address) noexcept {
        pectin_scanout_cursor_plane(this, image.shape.rect, {0, 0, image.shape.width, image.shape.height},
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
