// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>

// HDR10: 10 bits per color, the PQ curve and BT.2020 primaries.
namespace pectin::display::hdr {

// What a display's CTA extensions say about it. Zero brightness codes are not given.
struct Sink {
    bool pq, metadata, ten_bits, wide;
    uint8_t peak, average, darkest;
};

// The desktop's white until macOS sets the brightness of SDR content.
inline constexpr uint32_t usual_white = 200;

} // namespace pectin::display::hdr
