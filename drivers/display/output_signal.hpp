// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>
#include "vc_mailbox.hpp"
#include "board_timing.hpp"
#include "core_positions.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::hdmi_kms::calc {

using Timing = mbox::EdidTiming;

// BCM2712 data and clock drive settings in ascending pixel-clock order.
struct LaneDrive { uint32_t data, clock; };
inline constexpr LaneDrive kLaneProfiles[] = {
    {0x80828700u, 0x80828700u},
    {0xc0870000u, 0xc0870800u},
    {0x848f8700u, 0x849f8f00u},
};
using AviLocation = packet::Slot<2, 2>;
using HdrLocation = packet::Slot<7, 7>;

[[nodiscard]] constexpr raster_image::Request raster_input(const Timing& t) noexcept {
    return {
        .h = {t.width, t.h_blank, t.h_fp, t.h_sw},
        .v = {t.height, t.v_blank, t.v_fp, t.v_sw},
        .hpositive = (t.flags & mbox::kEdidFlagHPos) != 0,
        .vpositive = (t.flags & mbox::kEdidFlagVPos) != 0,
        .hz = t.pclk_hz,
    };
}

} // namespace pectin::hdmi_kms::calc

namespace pectin::board_signal {

[[nodiscard]] inline bool metadata(uint16_t width, uint16_t height, uint8_t vic, bool hdr,
                                   avi_image::Image& output) noexcept {
    return pectin_display_avi(width, height, vic, hdr, &output);
}

[[nodiscard]] inline bool high_requested(uint32_t hz, bool capable) noexcept {
    // Rate::High is the third classification. At exactly 340 MHz only
    // the PHY changes word mode, without requiring scrambling.
    return capable && pectin_display_classify(hz) == 2;
}

[[nodiscard]] inline uint32_t startup(uint32_t old, bool horizontal_positive,
                                      bool vertical_positive) noexcept {
    return pectin_display_startup(old, horizontal_positive, vertical_positive);
}

} // namespace pectin::board_signal
