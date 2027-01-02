#pragma once
#include "scanout.hpp"

namespace pectin::display::scanout {

// Legacy three-plane request. The routed 26B131 format uses different
// offsets and must never be decoded as a software frame.
struct SoftwarePlane {
    uint32_t slot, surface;
    Rect crop, destination;
};

struct SoftwareFrame {
    using Plane = SoftwarePlane;

    Plane planes[3]{};
    unsigned count = 0;
    uint32_t background;
    bool painted = false;

    SoftwareFrame(const uint32_t *words, uint32_t bytes, uint32_t previous) noexcept
        : background(previous) {
        if (!words || bytes < 0x108 || bytes == 0x6e0) return;
        count = pectin_scanout_software(words, planes, &background);
    }

    // Only the first successful plane initializes the background. Rejected
    // geometry must neither clear old pixels nor authorize a page flip.
    bool paint(Canvas target, const Plane &plane, Image image) noexcept {
        auto extent = [](Rect r, uint32_t width, uint32_t height) {
            Rect out;
            pectin_scanout_extent(r, width, height, &out);
            return out;
        };
        if (!target.draw(image, extent(plane.crop, image.width, image.height),
                         extent(plane.destination, target.width, target.height),
                         !painted, painted ? nullptr : &background)) return false;
        painted = true;
        return true;
    }
};

static_assert(sizeof(SoftwarePlane) == 40 && alignof(SoftwarePlane) == 4);
static_assert(offsetof(SoftwarePlane, crop) == 8 && offsetof(SoftwarePlane, destination) == 24);

} // namespace pectin::display::scanout
