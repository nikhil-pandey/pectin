#pragma once

#include "display_bcm2712.hpp"
#include "vc_mailbox.hpp"
#include "scanout.hpp"
#include "../../crates/driver-display/native/monitor.hpp"

namespace pectin::display {

// Align pixel centers without scaling. DMA allocation has already cleared the margins.
inline bool copy_boot_frame(scanout::Image source, scanout::Canvas target) noexcept {
    const auto w = source.width < target.width ? source.width : target.width;
    const auto h = source.height < target.height ? source.height : target.height;
    const auto centered = [w, h](uint32_t width, uint32_t height) {
        return scanout::Rect{int32_t(width / 2 - w / 2), int32_t(height / 2 - h / 2),
                             int32_t(w), int32_t(h)};
    };
    return target.draw(source, centered(source.width, source.height),
                       centered(target.width, target.height), true);
}

struct HvsPlane {
    uint64_t address;
    uint32_t width;
    uint32_t height;
    uint32_t pitch;
};

static_assert(sizeof(mbox::DisplaySettings) == 24 && offsetof(mbox::DisplaySettings, virtual_width) == 16);
static_assert(sizeof(HvsPlane) == 24 && offsetof(HvsPlane, width) == 8 && offsetof(HvsPlane, pitch) == 16);

inline constexpr uint64_t kFirmwareLimit = 0x40000000ULL;
inline constexpr uint32_t kScanoutPitchMask = 0x1ffffu;

template <uint32_t PageSize>
constexpr bool firmware_scanout_desc(const mbox::DisplaySettings &mode, const HvsPlane &plane,
                                     FramebufferDesc &out) noexcept {
    static_assert(PageSize > 0u && (PageSize & (PageSize - 1u)) == 0u);
    const uint32_t size = pectin_display_firmware_size(&mode, &plane, PageSize);
    if (!size) return false;
    out = {plane.address, mode.width, mode.height, mode.pitch, size};
    return true;
}

template <uint32_t PageSize>
constexpr bool firmware_scanouts_disjoint(const FramebufferDesc &a, const FramebufferDesc &b) noexcept {
    static_assert(PageSize > 0u && (PageSize & (PageSize - 1u)) == 0u);
    return pectin_display_disjoint(a.phys_addr, a.size, b.phys_addr, b.size, PageSize);
}

constexpr bool native_display_swap(const FramebufferDesc &output, const uint32_t src[4],
                                   const uint32_t dst[4]) noexcept {
    return src[0] == 0u && src[1] == 0u && src[2] == output.width && src[3] == output.height &&
           dst[0] == 0u && dst[1] == 0u && dst[2] == output.width && dst[3] == output.height;
}

} // namespace pectin::display
