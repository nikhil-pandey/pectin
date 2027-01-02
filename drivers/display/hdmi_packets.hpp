// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::hdmi_packets {

template <size_t Size>
struct Frame {
    uint8_t bytes[Size];
};

using AudioFrame = Frame<14>;
using AviFrame = Frame<17>;

namespace detail {

template <size_t Size>
constexpr void checksum(Frame<Size>& frame) noexcept {
    uint32_t sum = 0;
    for (auto byte : frame.bytes) sum += byte;
    frame.bytes[3] = static_cast<uint8_t>(0u - sum);
}

struct NValues {
    uint32_t hz32;
    uint32_t hz44;
    uint32_t hz48;
};

constexpr uint32_t select_n(NValues values, uint32_t sample_hz) noexcept {
    switch (sample_hz) {
        case 32000: return values.hz32;
        case 44100: return values.hz44;
        case 48000: return values.hz48;
        case 88200: return values.hz44 * 2;
        case 96000: return values.hz48 * 2;
        case 176400: return values.hz44 * 4;
        case 192000: return values.hz48 * 4;
        default: return 0;
    }
}

} // namespace detail

// Zero denotes an unsupported sample rate.
constexpr uint32_t base_n(uint32_t sample_hz) noexcept {
    return detail::select_n({4096, 6272, 6144}, sample_hz);
}

constexpr bool supported_rate(uint32_t sample_hz) noexcept {
    return base_n(sample_hz) != 0;
}

// The stream supplies the LPCM format, sample rate and sample width.
// The last byte names the speakers: stereo, 5.1 or 7.1 as defined by CTA-861.
constexpr AudioFrame lpcm_frame(uint32_t channels) noexcept {
    const uint8_t speakers = channels == 8 ? 0x13 : channels == 6 ? 0x0b : 0;
    AudioFrame frame{{0x84, 1, 10, 0, static_cast<uint8_t>(channels - 1), 0, 0, speakers}};
    detail::checksum(frame);
    return frame;
}

// All bool-returning builders leave out unchanged on failure.
constexpr bool audio_frame(uint32_t sample_hz, AudioFrame& out) noexcept {
    if (!supported_rate(sample_hz)) return false;
    out = lpcm_frame(2);
    return true;
}

constexpr bool avi_frame(bool a0, uint32_t aspect, uint32_t r, uint32_t vic, AviFrame& out,
                         bool bt2020 = false) noexcept {
    if (aspect > 2 || (r != 0 && r != 8) || vic > 127) return false;
    AviFrame frame{{0x82, 2, 13, 0, static_cast<uint8_t>(a0 ? 0x10 : 0),
                    static_cast<uint8_t>((aspect << 4) | r), 8, static_cast<uint8_t>(vic)}};
    if (bt2020) { // extended colorimetry, BT.2020 RGB
        frame.bytes[5] |= 0xc0;
        frame.bytes[6] |= 0x60;
    }
    detail::checksum(frame);
    out = frame;
    return true;
}

} // namespace pectin::hdmi_packets
