// SPDX-License-Identifier: MIT
#pragma once
#include "hvs_layout.hpp"
#include "bcm2712_resources.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::scanout_image {
inline constexpr uint32_t global_offset = 0x20;
using hvs_layout::list_base_bytes;
using hvs_layout::Channel;
using hvs_layout::channel;
inline constexpr uint32_t capacity = 4096;
using plane_program::Image;

// The priority registers are global, outside the per-channel stride.
constexpr uint32_t priority_offset(bool later) noexcept {
    return later ? 0x38u : 0xb8u;
}

// The start wraps, but the complete image must fit linearly in the word bank.
constexpr bool fits(uint32_t index) noexcept {
    constexpr auto count = sizeof(Image::words) / sizeof(uint32_t);
    static_assert(count > 0 && count <= capacity);
    return index % capacity <= capacity - count;
}

// Rust checks each channel against these aperture and priority limits.
static_assert(bcm2712_resources::hvs.size == 0x1a000);
static_assert(list_base_bytes % 4 == 0 && list_base_bytes + 4 * capacity <= bcm2712_resources::hvs.size);
static_assert(priority_offset(false) == 0xb8 && priority_offset(true) == 0x38);

[[nodiscard]] inline bool compose(bool later, uint32_t port, uint32_t width, uint32_t height,
    uint64_t base, uint32_t stride, uint32_t context, bool ten_bits, Image& image) noexcept {
    const display_link::PlaneRequest input{base, width, height, stride, context, port, later, ten_bits};
    return pectin_display_plane(&input, &image);
}
} // namespace pectin::scanout_image
