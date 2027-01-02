// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::hvs_layout {

struct Setup {
    uint32_t global;
    uint32_t priority_0, priority_1;
    uint32_t composite_buffer_0, composite_buffer_1, composite_buffer_2;
};

namespace detail {

// Pack each composite output buffer as upper and lower 16-bit boundaries.
consteval Setup make_setup() noexcept {
    constexpr uint32_t unit = 0x0f00u;
    constexpr uint32_t offset = 0x0010u;
    static_assert(unit <= 0xffffu / 9u);
    constexpr uint32_t high_0 = 9u * unit;
    constexpr uint32_t high_1 = 5u * unit;
    constexpr uint32_t high_2 = unit;
    static_assert(high_0 - high_1 == 0x3c00u && high_1 - high_2 == 0x3c00u);

    static_assert(offset <= high_0 - high_1 && offset <= high_1 - high_2);
    constexpr uint32_t low_0 = high_1 + offset;
    constexpr uint32_t low_1 = high_2 + offset;
    constexpr uint32_t low_2 = 0u;
    static_assert(high_0 - low_0 == 0x3bf0u);
    static_assert(high_1 - low_1 == 0x3bf0u);
    static_assert(high_2 - low_2 == 0x0f00u);

    return {
        .global = 0x802000f0u,
        .priority_0 = 0xffffffffu,
        .priority_1 = 0xffffffffu,
        .composite_buffer_0 = (high_0 << 16u) | low_0,
        .composite_buffer_1 = (high_1 << 16u) | low_1,
        .composite_buffer_2 = (high_2 << 16u) | low_2,
    };
}

} // namespace detail

inline constexpr Setup setup = detail::make_setup();
static_assert(setup.composite_buffer_0 == 0x87004b10u);
static_assert(setup.composite_buffer_1 == 0x4b000f10u);
static_assert(setup.composite_buffer_2 == 0x0f000000u);

// Byte offsets from the HVS aperture for channels 0 through 2.
struct Channel {
    uint32_t control0, control1, head, buffer, status, active;
};

static_assert(sizeof(Channel) == 24 && alignof(Channel) == 4);
static_assert(offsetof(Channel, head) == 8 && offsetof(Channel, active) == 20);

[[nodiscard]] inline Channel channel(bool later, uint32_t index) noexcept {
    Channel result{};
    pectin_display_channel(later, index, &result);
    return result;
}

// Fixed destinations for the shared, compile-time composite buffer setup.
// The Rust channel offset checks cover these same three positions per revision.
inline constexpr uint32_t buffer_offsets[2][3] = {
    {0x40, 0x60, 0x80},
    {0x114, 0x154, 0x194},
};

inline constexpr uint32_t list_base_bytes = 0x4000;
static_assert(list_base_bytes + 32u * 4u == 0x4080u);

} // namespace pectin::hvs_layout
