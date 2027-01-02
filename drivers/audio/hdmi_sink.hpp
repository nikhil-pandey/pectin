// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::hdmi_packets {

// Rates that a sink takes per channel count (2, 6 or 8) and sample size (16, 20 or 24 bits),
// as bits 0..6 in CTA order, 32 through 192 kHz.
struct LpcmRates {
    uint8_t rates[3][3];

    constexpr bool operator==(const LpcmRates&) const = default;
};

static_assert(sizeof(LpcmRates) == 9 && alignof(LpcmRates) == 1);

extern "C" LpcmRates pectin_audio_rates(const uint8_t *edid, size_t length) noexcept;

inline LpcmRates lpcm_rates(const uint8_t *edid, size_t length) noexcept {
    return pectin_audio_rates(edid, length);
}

} // namespace pectin::hdmi_packets
