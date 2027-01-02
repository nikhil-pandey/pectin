// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>

#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/edid.hpp"
#endif
#include "avi_image.hpp"

// HDR10: 10 bits per color, the PQ curve and BT.2020 primaries.
namespace pectin::display::hdr {

// What a display's CTA extensions say about it. Zero brightness codes are not given.
struct Sink {
    bool pq, metadata, ten_bits, wide;
    uint8_t peak, average, darkest;
};

// 50 * 2^(code / 32) nits, within a third of a percent.
inline uint32_t nits(uint8_t code) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    return pectin_display_hdr_nits(code);
#else
    const uint32_t part = code & 31u;
    return (50u * (4096u + 84u * part + 11u * part * part / 8u) << (code >> 5)) >> 12;
#endif
}

// The Dynamic Range and Mastering InfoFrame as it lies in packet RAM, seven bytes in two words.
inline avi_image::Image infoframe(uint8_t peak) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    avi_image::Image out{};
    pectin_display_hdr_infoframe(peak, out.words);
    return out;
#else
    // Primaries and white point of BT.2020 in steps of 0.00002, then the brightest and the
    // darkest color, the brightest pixel and the brightest picture (not given).
    const uint32_t brightest = nits(peak);
    const uint32_t values[12] = {35400, 14600, 8500, 39850, 6550, 2300, 15635, 16450,
                                 brightest, 0, brightest, 0};
    uint8_t bytes[35] = {0x87, 1, 26, 0, 2 /* PQ */, 0 /* static metadata type 1 */};
    for (unsigned i = 0; i < 12; ++i) {
        bytes[6 + 2 * i] = static_cast<uint8_t>(values[i]);
        bytes[7 + 2 * i] = static_cast<uint8_t>(values[i] >> 8);
    }
    unsigned sum = 0;
    for (uint8_t byte : bytes) sum += byte;
    bytes[3] = static_cast<uint8_t>(0u - sum);

    avi_image::Image out{};
    for (unsigned i = 0; i < 9; ++i) {
        const uint8_t *from = bytes + i / 2 * 7 + (i & 1u) * 3;
        out.words[i] = from[0] | uint32_t{from[1]} << 8 | uint32_t{from[2]} << 16 |
                       (i & 1u ? uint32_t{from[3]} << 24 : 0u);
    }
    return out;
#endif
}

// The desktop's white until macOS sets the brightness of SDR content.
inline constexpr uint32_t usual_white = 200;

} // namespace pectin::display::hdr
