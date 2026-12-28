// SPDX-License-Identifier: MIT
#pragma once
#include "hdmi_clock_bcm2712.hpp"
#include "link_synthesis.hpp"
#include "tmds_link.hpp"
#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/link_policy.hpp"
#endif

namespace pectin::transmit_values {
using link_synthesis::Plan;
inline constexpr auto link = [] {
    constexpr auto p = hdmi_clock::policy;
    static_assert(p.max_pixel_hz == tmds_link::high_max_rate);
    // The PHY changes word mode at 340 MHz. SCDC is required only above it.
    return link_synthesis::Config{
        {p.reference_hz, p.stride, p.scale, p.min_index, p.max_index, 1, p.count_mask,
         {p.lower_hz, clock_selection::Endpoint::closed},
         {p.upper_hz, clock_selection::Endpoint::open}},
        p.min_pixel_hz, p.max_pixel_hz, true, 2,
        p.divider_bias, p.count_tag, 340'000'000, 0, 3,
    };
}();

// The ceiling of each lane profile is inclusive in Hz.
inline constexpr uint64_t ceilings[] = {222'000'000 - 1, 297'000'000 - 1, tmds_link::high_max_rate};
static_assert(link_synthesis::valid(link, ceilings));
[[nodiscard]] constexpr Plan make_plan(uint32_t hz) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    static_assert(sizeof(Plan) == 48 && alignof(Plan) == 8);
    static_assert(offsetof(Plan, divider) == 8 && offsetof(Plan, nominal) == 16);
    static_assert(offsetof(Plan, count) == 24 && offsetof(Plan, divider_word) == 28);
    static_assert(offsetof(Plan, count_word) == 32 && offsetof(Plan, word_mode) == 36 &&
                  offsetof(Plan, profile) == 40);
    if (!__builtin_is_constant_evaluated()) {
        Plan plan{};
        pectin_display_make_plan(hz, &plan);
        return plan;
    }
#endif
    return link_synthesis::compose<link, ceilings>(hz);
}
} // namespace pectin::transmit_values
