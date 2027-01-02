#pragma once

#include "scanout.hpp"
#include "tint.hpp"

namespace pectin::display::cursor {

// 26B131 submits a BGRA cursor surface independently of the size of its
// destination in output pixels. Match the display's advertised RGB scale.
// IOMFBSupportsGPLite selects this layer, the same one as on Apple silicon.
constexpr unsigned source_side = 128;
constexpr unsigned source_bytes = source_side * source_side * sizeof(uint32_t);
constexpr unsigned max_scale = 4;
constexpr unsigned bank_bytes = source_bytes;
constexpr unsigned banks = 3;

static_assert(banks * bank_bytes == 192 * 1024 && source_bytes == 65536);
static_assert(source_side * sizeof(uint32_t) % 64 == 0 && source_bytes <= bank_bytes);

struct Update {
    uint32_t surface;
    scanout::Rect source;
    scanout::Rect destination;
};

struct Submission {
    uint32_t updates;
    uint32_t surfaces[4];
    scanout::Rect desktop;
    Update cursor;
    bool move_cursor;
};
static_assert(sizeof(Submission) == 76 && alignof(Submission) == 4);
static_assert(offsetof(Submission, updates) == 0 && offsetof(Submission, surfaces) == 4);
static_assert(offsetof(Submission, desktop) == 20 && offsetof(Submission, cursor) == 36);
static_assert(offsetof(Submission, move_cursor) == 72);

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
};
enum Change : uint32_t { unchanged, geometry, bitmap };
static_assert(sizeof(Snapshot) == 32 && alignof(Snapshot) == 8 && offsetof(Snapshot, shape) == 8);
static_assert(unchanged == 0 && geometry == 1 && bitmap == 2);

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
