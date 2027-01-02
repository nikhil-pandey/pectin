// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::hvs_layout {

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

inline constexpr uint32_t list_base_bytes = 0x4000;
static_assert(list_base_bytes + 32u * 4u == 0x4080u);

} // namespace pectin::hvs_layout
