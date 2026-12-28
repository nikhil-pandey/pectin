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
inline constexpr uint8_t kLpcmChannels[] = {2, 6, 8};
inline constexpr uint8_t kLpcmBits[] = {16, 20, 24};

struct EdidAudio {
    LpcmRates lpcm; // By channel count alone. See lpcm_rates for the speakers.
    uint16_t speakers; // The first two bytes of the Speaker Allocation Data Block.
    bool complete; // All blocks declared by a trusted base are present.
    bool malformed; // Detected error within the fields examined.
};

namespace detail {

enum class Profile { inspection, compatibility };

constexpr bool block_checksum(const uint8_t* block) noexcept {
    uint32_t sum = 0;
    for (size_t i = 0; i < 128; ++i) sum += block[i];
    return (sum & 255) == 0;
}

template<Profile profile>
constexpr void audio_collection(const uint8_t* block, EdidAudio& result) noexcept {
    const size_t end = block[2];
    for (size_t pos = 4; pos < end;) {
        const auto header = block[pos++];
        const size_t length = header & 31;
        if (length > end - pos) {
            if constexpr (profile == Profile::inspection) result.malformed = true;
            return;
        }
        const auto* payload = block + pos;
        pos += length;
        if (header >> 5 == 4) {
            if (length >= 1) result.speakers |= payload[0];
            if (length >= 2) result.speakers |= static_cast<uint16_t>(payload[1] << 8);
        }
        if (header >> 5 != 1) continue;
        if (!length || length % 3) {
            if constexpr (profile == Profile::inspection) result.malformed = true;
            continue;
        }
        for (size_t i = 0; i < length; i += 3) {
            const auto* sad = payload + i;
            if (((sad[0] >> 3) & 15) != 1) continue;
            if constexpr (profile == Profile::compatibility) {
                if (sad[0] & 0x80) continue;
            } else if ((sad[0] & 0x80) || (sad[1] & 0x80) || (sad[2] & 0xf8)) {
                result.malformed = true;
            }
            // A descriptor names the most channels, so it covers smaller counts as well.
            for (size_t c = 0; c < sizeof(kLpcmChannels); ++c)
                for (size_t b = 0; b < sizeof(kLpcmBits); ++b)
                    if ((sad[0] & 7) + 1 >= kLpcmChannels[c] && (sad[2] >> b & 1))
                        result.lpcm.rates[c][b] |= sad[1] & 0x7f;
        }
    }
}

template<Profile profile>
constexpr EdidAudio parse_edid(const uint8_t* bytes, size_t size) noexcept {
    if (!bytes || size < 128) return {};
    constexpr uint8_t header[] = {0, 255, 255, 255, 255, 255, 255, 0};
    for (size_t i = 0; i < sizeof(header); ++i)
        if (bytes[i] != header[i]) return {{}, 0, false, true};
    if (!block_checksum(bytes)) return {{}, 0, false, true};

    const size_t declared = 1u + bytes[126];
    const size_t available = size / 128;
    EdidAudio result{};
    if constexpr (profile == Profile::inspection) result.complete = available >= declared;
    int flags = -1;
    for (size_t i = 1; i < declared && i < available; ++i) {
        const auto* block = bytes + 128 * i;
        if (!block_checksum(block)) {
            if constexpr (profile == Profile::inspection) result.malformed = true;
            continue;
        }
        if (block[0] != 2) continue;
        const auto end = block[2];
        const bool invalid_end = end != 0 && (end < 4 || end > 127);
        if constexpr (profile == Profile::inspection) {
            if (block[1] != 2 && block[1] != 3) continue;
            if (flags != -1 && flags != block[3]) result.malformed = true;
            flags = block[3];
        } else if (invalid_end) {
            continue; // Reject even the flag in compatibility mode.
        }
        if (block[3] & 0x40) result.lpcm.rates[0][0] |= 7;
        if constexpr (profile == Profile::inspection) {
            if (block[1] == 2) continue; // No collection in revision 2.
            if (invalid_end) {
                result.malformed = true;
                continue;
            }
        }
        audio_collection<profile>(block, result);
    }
    return result;
}

} // namespace detail

// Keep valid rates from complete blocks even if later extensions are missing.
constexpr EdidAudio inspect_edid(const uint8_t* bytes, size_t size) noexcept {
    return detail::parse_edid<detail::Profile::inspection>(bytes, size);
}

#ifdef PECTIN_CPP_REFERENCE
// 5.1 needs a front pair, LFE, center and one more pair. 7.1 needs two more. The pairs behind and beside the
// listener have moved between bits in CTA-861, so any of the three counts.
constexpr bool has_speakers(uint16_t speakers, unsigned channels) noexcept {
    if (channels <= 2) return true;
    const unsigned pairs = (speakers >> 3 & 1) + (speakers >> 6 & 1) + (speakers >> 11 & 1);
    return (speakers & 7) == 7 && pairs >= (channels - 4) / 2;
}

// Ignore extensions with invalid offsets and audio descriptors with bit 7 set in byte 1.
constexpr LpcmRates lpcm_rates(const uint8_t* bytes, size_t size) noexcept {
    const auto audio = detail::parse_edid<detail::Profile::compatibility>(bytes, size);
    LpcmRates out = audio.lpcm;
    for (size_t c = 0; c < sizeof(kLpcmChannels); ++c)
        if (!has_speakers(audio.speakers, kLpcmChannels[c]))
            for (auto& rates : out.rates[c]) rates = 0;
    return out;
}
#else
static_assert(sizeof(LpcmRates) == 9 && alignof(LpcmRates) == 1);

extern "C" {
LpcmRates pectin_audio_rates(const uint8_t *edid, size_t length) noexcept;
bool pectin_audio_has_speakers(uint16_t speakers, unsigned channels) noexcept;
}

inline LpcmRates lpcm_rates(const uint8_t *edid, size_t length) noexcept {
    return pectin_audio_rates(edid, length);
}

inline bool has_speakers(uint16_t speakers, unsigned channels) noexcept {
    return pectin_audio_has_speakers(speakers, channels);
}
#endif

} // namespace pectin::hdmi_packets
