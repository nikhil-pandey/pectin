// SPDX-License-Identifier: MIT
#pragma once
#include "timing_program.hpp"
#include "progressive_timing.hpp"
#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/link_policy.hpp"
#endif

namespace pectin::raster_image {
using timing_program::Image;
using timing_program::Request;

#ifdef PECTIN_RUST_DISPLAY
using raster_request::Axis;
static_assert(sizeof(Axis) == 8 && alignof(Axis) == 2);
static_assert(offsetof(Axis, blanking) == 2 && offsetof(Axis, front) == 4 && offsetof(Axis, sync) == 6);
static_assert(sizeof(Request) == 24 && alignof(Request) == 4);
static_assert(offsetof(Request, v) == 8 && offsetof(Request, hpositive) == 16);
static_assert(offsetof(Request, vpositive) == 17 && offsetof(Request, hz) == 20);
static_assert(sizeof(Image) == 36 && alignof(Image) == 4);
static_assert(offsetof(Image, y2alt) == 16 && offsetof(Image, counts) == 20);
#endif

inline constexpr auto contract = [] {
    using enum timing_program::Source;
    constexpr auto project = timing_program::Mode::low_bits;
    return timing_program::Layout<4>{{
        {hactive,      0,  0, 14, project},
        {hfront,       0, 16, 13, project},
        {hsync,        1,  0, 11, project},
        {hremaining,   1, 16, 11, project},
    }};
}();
static_assert(timing_program::valid(contract));
static_assert((progressive_timing::polarities(true, true) & 0xffff3fffu) == 0);

// Both the PixelValve and HDMI encoder must fit the vertical blanking counts.
[[nodiscard, gnu::always_inline]] constexpr bool fits_vertical(raster_request::Axis v) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    if (!__builtin_is_constant_evaluated()) return pectin_display_fits_vertical(v);
#endif
    const auto back = raster_request::remaining(v);
    return v.sync > 0 && v.sync <= 31 && back > 0 && back <= 511;
}

[[nodiscard]] constexpr bool prepare(Request request, uint64_t base,
                                     uint32_t line_bytes, Image& image) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    if (!__builtin_is_constant_evaluated()) return pectin_display_raster(&request, base, line_bytes, &image);
#endif
    if (!fits_vertical(request.v)) return false;
    Image draft{};
    if (!timing_program::prepare<contract>(request, base, line_bytes, draft))
        return false;
    progressive_timing::Pair field{};
    if (!progressive_timing::encode(draft.counts, field)) return false;
    draft.x1 |= progressive_timing::polarities(request.hpositive, request.vpositive);
    draft.y1 = field.first;
    draft.y2 = draft.y2alt = field.second;
    image = draft;
    return true;
}
} // namespace pectin::raster_image
