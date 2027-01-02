#pragma once

#include "transfer.hpp"
#include "scanout.hpp"

namespace pectin::display::hvs {

// BCM2712 HVS6 linear RGB planes. The hardware walks a variable-length
// instruction stream. A scaled plane has a second size before its pointers.
constexpr uint32_t end = 1u << 31;
constexpr uint32_t context = 0xc0c0c0c0u;

// Eight subpixel phases of a linear filter, sampled at phase centers.
// Four 9-bit taps per phase, normalized to 256. The second half mirrors
// the first in word order with a padding tap at the axis of symmetry.
constexpr unsigned filter_words = 11;
inline uint32_t coefficient_word(unsigned i) noexcept {
    return pectin_scanout_coefficient(i);
}

// Each port owns 512 line-buffer units (128 component samples per unit).
// Fixed-alpha RGB uses at most 4096 * 3 * 4 / 128 = 384 for polyphase,
// or 4096 * 4 * 2 / 128 = 256 for trapezoid. Reserve the tail for RGBA.
constexpr unsigned port_lines = 512;
constexpr unsigned desktop_lines = 384;

struct Plane {
    static constexpr unsigned limit = 19;
    uint32_t words[limit]{};
    unsigned size = 0;
};

// QuartzCore leaves room around the desktop for underscan and for modes of
// another shape, the same on opposite sides. Empty for the whole output.
inline scanout::Rect inset(scanout::Rect area, uint32_t width, uint32_t height) noexcept {
    scanout::Rect result{};
    pectin_scanout_inset(area, width, height, &result);
    return result;
}

struct Desktop : Plane {
    // The area comes from inset(). It is ignored if the picture would have to
    // shrink below half its size, the limit that the driver reports to macOS.
    Desktop(const uint32_t (&base)[8], Raster source, uint32_t width, uint32_t height,
            unsigned port, uint32_t filter_address, scanout::Rect area = {}) noexcept {
        pectin_scanout_desktop(this, base, source, {width, height, port, filter_address}, area);
    }
};

static_assert(sizeof(Plane) == 80 && alignof(Plane) == 4 && offsetof(Plane, size) == 76);

} // namespace pectin::display::hvs
