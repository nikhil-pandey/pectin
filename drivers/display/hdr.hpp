// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>

#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/edid.hpp"
#endif
#include "avi_image.hpp"
#include "tint.hpp"

// HDR10: 10 bits per color, the PQ curve and BT.2020 primaries.
namespace pectin::display::hdr {

// What a display's CTA extensions say about it. Zero brightness codes are not given.
struct Sink {
    bool pq, metadata, ten_bits, wide;
    uint8_t peak, average, darkest;

    constexpr bool ready() const noexcept { return pq && metadata && ten_bits && wide; }

    // The caller verifies the tag and checksum of the 128-byte CTA extension.
    void read(const uint8_t *cta) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        static_assert(sizeof(Sink) == 7 && alignof(Sink) == 1);
        static_assert(offsetof(Sink, peak) == 4 && offsetof(Sink, darkest) == 6);
        pectin_display_hdr_sink(this, cta);
#else
        const unsigned end = cta[1] >= 3 && cta[2] <= 127 ? cta[2] : 0;
        for (unsigned at = 4; at < end;) {
            const unsigned size = cta[at] & 31, tag = cta[at] >> 5;
            const uint8_t *data = cta + at + 1;
            if (at + size >= end) return;
            at += size + 1;
            if (tag == 3 && size >= 6 && data[0] == 0x03 && data[1] == 0x0c && data[2] == 0x00) {
                ten_bits = data[5] & 0x10;
            } else if (tag == 7 && size >= 2 && data[0] == 5) {
                wide = data[1] & 0x80;
            } else if (tag == 7 && size >= 3 && data[0] == 6) {
                pq = data[1] & 4;
                metadata = data[2] & 1;
                peak = size >= 4 ? data[3] : 0;
                average = size >= 5 ? data[4] : 0;
                darkest = size >= 6 ? data[5] : 0;
            }
        }
#endif
    }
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

// For a display that does not give its peak: 1000 nits.
inline constexpr uint8_t usual_peak = 138;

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

#ifdef PECTIN_RUST_DISPLAY
inline uint32_t pointer(uint32_t bgra, uint32_t white, const tint::Light &tint = {}) noexcept {
    return pectin_display_hdr_pointer(bgra, white, &tint);
}

inline uint32_t sdr_pointer(uint32_t bgra, const tint::Light &tint) noexcept {
    return pectin_display_sdr_pointer(bgra, &tint);
}
#else
namespace detail {

constexpr double exponential(double x) noexcept {
    int halvings = 0;
    while (x > 0.01 || x < -0.01) x /= 2, ++halvings;
    double sum = 1 + x * (1 + x / 2 * (1 + x / 3 * (1 + x / 4)));
    while (halvings--) sum *= sum;
    return sum;
}
constexpr double logarithm(double x) noexcept {
    double y = 0;
    for (; x > 1.4; x /= 2) y += 0.6931471805599453;
    for (; x < 0.7; x *= 2) y -= 0.6931471805599453;
    const double z = (x - 1) / (x + 1), z2 = z * z;
    return y + 2 * z * (1 + z2 * (1.0 / 3 + z2 * (1.0 / 5 + z2 * (1.0 / 7 + z2 / 9))));
}
constexpr double power(double x, double y) noexcept { return x > 0 ? exponential(y * logarithm(x)) : 0; }

// 16-bit light of the 8-bit sRGB codes, and 8-bit PQ codes for light in steps of 1 / 65535 nit,
// sixteen in every octave.
struct Curves {
    uint16_t light[256];
    uint8_t pq[30 * 16];
};
consteval Curves make_curves() {
    Curves out{};
    for (int i = 0; i < 256; ++i) {
        const double v = i / 255.0;
        out.light[i] = static_cast<uint16_t>(65535 * (v > 0.04045 ? power((v + 0.055) / 1.055, 2.4) : v / 12.92) + 0.5);
    }
    for (int i = 0; i < 30 * 16; ++i) {
        const double nits = double(1u << i / 16) * (1 + (i % 16 + 0.5) / 16) / 65535;
        const double y = power(nits < 10000 ? nits / 10000 : 1, 0.1593017578125);
        out.pq[i] = static_cast<uint8_t>(255 * power((0.8359375 + 18.8515625 * y) / (1 + 18.6875 * y), 78.84375) + 0.5);
    }
    return out;
}
inline constexpr Curves curves = make_curves();

constexpr uint32_t pq(uint32_t light) noexcept {
    if (!light) return 0;
    const unsigned octave = 31u - __builtin_clz(light);
    const uint32_t step = octave > 4 ? light >> (octave - 4) : light << (4 - octave);
    return octave < 30 ? curves.pq[octave * 16 + (step & 15u)] : 255u;
}

} // namespace detail

// An sRGB pixel with straight alpha, as PQ codes at this many nits for white. The display blends
// PQ codes, so alpha changes too: black lets as much of a white desktop through as in SDR.
constexpr uint32_t pointer(uint32_t bgra, uint32_t white, const tint::Light &tint = {}) noexcept {
    constexpr uint32_t bt2020[3][3] = {{41115, 21580, 2841}, {4529, 60261, 746}, {1074, 5768, 58694}};
    const uint32_t from[3] = {detail::curves.light[tint.tone(bgra >> 16 & 255)],
                              detail::curves.light[tint.tone(bgra >> 8 & 255)],
                              detail::curves.light[tint.tone(bgra & 255)]};
    const uint32_t through = detail::pq(detail::curves.light[255 - (bgra >> 24)] * white);
    uint32_t out = 255 - through * 255 / detail::pq(65535u * white);
    uint32_t light[3]{};
    for (unsigned i = 0; i < 3; ++i) {
        const auto &row = bt2020[i];
        light[i] = static_cast<uint32_t>((uint64_t{from[0]} * row[0] + uint64_t{from[1]} * row[1] +
                                          uint64_t{from[2]} * row[2]) >> 16);
    }
    tint.apply(light);   // like the desktop, in the display's own primaries
    for (uint32_t part : light) out = out << 8 | detail::pq(part * white);
    return out;
}

// The same pixel for an SDR display.
constexpr uint32_t sdr_pointer(uint32_t bgra, const tint::Light &tint) noexcept {
    if (!tint.on) return bgra;
    uint32_t light[3] = {detail::curves.light[tint.tone(bgra >> 16 & 255)],
                         detail::curves.light[tint.tone(bgra >> 8 & 255)], detail::curves.light[tint.tone(bgra & 255)]};
    tint.apply(light);
    uint32_t out = bgra >> 24;
    for (uint32_t part : light) {
        unsigned code = 0;   // the nearest sRGB code
        for (unsigned step = 128; step; step /= 2)
            if (detail::curves.light[code + step] <= part) code += step;
        if (code < 255 && detail::curves.light[code + 1] - part < part - detail::curves.light[code]) ++code;
        out = out << 8 | code;
    }
    return out;
}

#endif

} // namespace pectin::display::hdr
