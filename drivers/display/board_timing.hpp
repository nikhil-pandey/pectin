// SPDX-License-Identifier: MIT
#pragma once
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::raster_image {
using timing_program::Image;
using timing_program::Request;

[[nodiscard]] inline bool prepare(Request request, uint64_t base, uint32_t line_bytes, Image& image) noexcept {
    return pectin_display_raster(&request, base, line_bytes, &image);
}
} // namespace pectin::raster_image
