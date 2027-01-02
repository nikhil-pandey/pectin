#pragma once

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
};
static_assert(sizeof(Snapshot) == 32 && alignof(Snapshot) == 8 && offsetof(Snapshot, shape) == 8);
static_assert(Snapshot::unchanged == 0 && Snapshot::geometry == 1 && Snapshot::bitmap == 2);

struct Frame {
    Raster layout;
    scanout::Rect area;
    uint32_t width, height, port, channel;
    bool later, secondary, blanked;
};
static_assert(sizeof(Frame) == 48 && alignof(Frame) == 4);
static_assert(offsetof(Frame, layout) == 0 && offsetof(Frame, area) == 12);
static_assert(offsetof(Frame, width) == 28 && offsetof(Frame, height) == 32);
static_assert(offsetof(Frame, port) == 36 && offsetof(Frame, channel) == 40);
static_assert(offsetof(Frame, later) == 44 && offsetof(Frame, secondary) == 45 && offsetof(Frame, blanked) == 46);

struct Bitmap {
    const uint32_t *shadow;
    volatile uint32_t *banks;
    const tint::Light *tint;
    uint64_t address;
    uint32_t white; // desktop white in nits, or zero for SDR
    bool upload;
};
static_assert(sizeof(Bitmap) == 40 && alignof(Bitmap) == 8);
static_assert(offsetof(Bitmap, shadow) == 0 && offsetof(Bitmap, banks) == 8 && offsetof(Bitmap, tint) == 16);
static_assert(offsetof(Bitmap, address) == 24 && offsetof(Bitmap, white) == 32 && offsetof(Bitmap, upload) == 36);

struct Storage {
    unsigned images[banks]{};
    unsigned current{};
};
static_assert(sizeof(Storage) == 16 && alignof(Storage) == 4);
static_assert(offsetof(Storage, images) == 0 && offsetof(Storage, current) == 12);

static_assert(sizeof(Update) == 36 && alignof(Update) == 4 && offsetof(Update, destination) == 20);

} // namespace pectin::display::cursor
