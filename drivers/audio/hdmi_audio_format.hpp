#pragma once

#include "audio_transport.hpp"
#include "iec_tags.hpp"
#include "bcm2712_resources.hpp"
#include "cta_rates.hpp"
#include "sample_clock.hpp"
#include "pcm_format.hpp"
#include "audio_image.hpp"
#include "hdmi_audio_bcm2712.hpp"
#include "hdmi_packets.hpp"
#include "hdmi_sink.hpp"
#include "hdmi_clock_bcm2712.hpp"

#include <stddef.h>
#include <stdint.h>

// See Project Malum: https://github.com/Cam396/ProjectMalum/commit/bf11e5c
// See Linux: https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c
namespace pectin::hdmi_audio {

inline constexpr uint32_t kMaxChannels = 8;
inline constexpr uint32_t kBlockFrames = audio_transport::frames_per_block;
inline constexpr uint32_t kRingFrames = 64 * kBlockFrames;
inline constexpr uint32_t kMaxDmaBytes = kRingFrames * kMaxChannels * sizeof(uint32_t);

constexpr uint32_t dma_bytes(uint32_t channels) noexcept {
    return kRingFrames * channels * static_cast<uint32_t>(sizeof(uint32_t));
}

template<uint32_t Hz>
consteval uint32_t pcm_fields() noexcept {
    uint32_t word{};
    return pcm_format::encode(Hz, word) ? word : 0;
}

inline constexpr uint32_t kPcmType = pcm_fields<48000>() & 0x00ff0000u;
static_assert(kPcmType != 0);

struct PcmRate {
    uint32_t hz, mai_divider;
    uint8_t cta_bit, mai_code;
    uint8_t iec_code = status_rate(hz);

    constexpr uint32_t mai_format() const noexcept {
        return kPcmType | (uint32_t{mai_code} << 8);
    }

    static constexpr uint8_t status_rate(uint32_t hz) noexcept {
        audio_transport::FrequencyNibbles rate{};
        return audio_transport::frequency_nibbles(hz, rate) ? rate.actual : 0xff;
    }
    uint32_t n = hdmi_packets::base_n(hz);
};

struct StreamWords {
    uint32_t run, config, mapping, packet, recovery_n, cts;
};

template<uint32_t Hz>
consteval PcmRate pcm_rate() noexcept {
    constexpr uint32_t fields = pcm_fields<Hz>();
    static_assert(fields != 0, "Unsupported PCM rate");
    constexpr auto cta_bit = cta_rates::flag(Hz);
    static_assert(cta_bit != 0);
    // MAI encodes the reduced DVP/sample rate ratio as N : (M - 1).
    constexpr auto ratio = sample_clock::divide(bcm2712_resources::dvp_input_hz, Hz,
                                                UINT32_MAX >> 8, 256);
    static_assert(ratio.status == sample_clock::Status::exact);
    constexpr uint32_t divider = (ratio.numerator << 8) | (ratio.denominator - 1);
    constexpr PcmRate rate{Hz, divider,
                           cta_bit, static_cast<uint8_t>(fields >> 8)};
    static_assert(rate.mai_format() == fields);
    return rate;
}

// With no requested rate, the first supported entry wins.
inline constexpr PcmRate kPcmRates[] = {
    pcm_rate<48000>(),
    pcm_rate<44100>(),
    pcm_rate<32000>(),
    pcm_rate<96000>(),
    pcm_rate<88200>(),
    pcm_rate<192000>(),
    pcm_rate<176400>(),
};

static_assert([] {
    for (const auto &rate : kPcmRates)
        if (!rate.n || rate.iec_code > 15) return false;
    return true;
}());

constexpr const PcmRate *supported_rate(uint8_t mask, uint32_t hz) noexcept {
    for (const auto &rate : kPcmRates) {
        if ((mask & rate.cta_bit) && (hz == 0 || hz == rate.hz)) return &rate;
    }
    return nullptr;
}

constexpr uint32_t tmds_clock(uint32_t rm, uint32_t vco, uint32_t ref, uint32_t post) noexcept {
    constexpr auto p = hdmi_clock::policy;
    if ((ref & 0x23ffu) != hdmi_phy::reference ||
        (post & 31u) != hdmi_phy::post ||
        !(vco & p.divider_bias) || !(vco & hdmi_clock::divider_mask) || !(rm & p.count_tag)) return 0;
    return hdmi_clock::decode(rm & p.count_mask, vco & hdmi_clock::divider_mask);
}

#ifdef PECTIN_CPP_REFERENCE
constexpr const PcmRate *supported_format(const LpcmRates &sink, const StreamFormat &format) noexcept {
    for (size_t c = 0; c < sizeof(hdmi_packets::kLpcmChannels); ++c)
        for (size_t b = 0; b < sizeof(hdmi_packets::kLpcmBits); ++b)
            if (format.channels == hdmi_packets::kLpcmChannels[c] && format.bits == hdmi_packets::kLpcmBits[b])
                return format.hz ? supported_rate(sink.rates[c][b], format.hz) : nullptr;
    return nullptr;
}

// Stereo at the preferred rate, with the most bits that the sink lists for it.
constexpr StreamFormat default_format(const LpcmRates &sink) noexcept {
    for (const auto &rate : kPcmRates)
        for (size_t b = sizeof(hdmi_packets::kLpcmBits); b-- > 0;)
            if (sink.rates[0][b] & rate.cta_bit) return {rate.hz, 2, hdmi_packets::kLpcmBits[b]};
    return {};
}

// Surround needs one packet per frame, 32 TMDS clocks each, in the horizontal blanking behind 58 clocks for
// HDCP, 12 of preamble and 4 of guard band. The words are the HDMI core's timing and color depth. Depth 5
// means 10 bits per color, which takes 5 clocks for 4 pixels.
constexpr uint32_t packets_per_second(uint32_t tmds, uint32_t horizontal_a, uint32_t horizontal_b,
                                      uint32_t depth) noexcept {
    const uint32_t scale = (depth & 15u) > 4 ? depth & 15u : 4;
    const uint32_t active = (horizontal_a & 0x3fffu) * scale / 4;
    const uint32_t blank = ((horizontal_a >> 16 & 0x1fffu) + (horizontal_b & 0x7ffu) +
                            (horizontal_b >> 16 & 0x7ffu)) * scale / 4;
    constexpr uint32_t overhead = 58 + 12 + 4;
    if (!active || blank < overhead) return 0;
    return (blank - overhead) / 32 * (tmds / (active + blank));
}

// Clock regeneration takes up to 1500 packets per second. Two channels share a packet between four frames,
// which every mode has room for.
constexpr bool fits_link(uint32_t channels, uint32_t hz, uint32_t packets) noexcept {
    return channels == 2 || hz + 1500 <= packets;
}

constexpr LpcmRates fitting_rates(LpcmRates sink, uint32_t packets) noexcept {
    for (size_t c = 0; c < sizeof(hdmi_packets::kLpcmChannels); ++c)
        for (const auto &rate : kPcmRates)
            if (!fits_link(hdmi_packets::kLpcmChannels[c], rate.hz, packets))
                for (auto &rates : sink.rates[c]) rates &= static_cast<uint8_t>(~rate.cta_bit);
    return sink;
}

// Store the software preamble tag in the low nibble of each MAI word.
constexpr uint32_t mai_tag(audio_transport::Preamble preamble) noexcept {
    using audio_transport::Preamble;
    using iec_tags::Role;
    constexpr auto w = iec_tags::tag(Role::W);
    constexpr auto b = iec_tags::tag(Role::B);
    constexpr auto m = iec_tags::tag(Role::M);
    return preamble == Preamble::W ? w : preamble == Preamble::B ? b : m;
}

// Channel status codes for the sample size.
constexpr uint8_t iec_word_length(uint32_t bits) noexcept {
    return bits == 24 ? 0x0b : bits == 20 ? 0x0a : 0x02;
}

// macOS puts the center before the LFE channel. HDMI has them the other way around.
constexpr uint32_t hdmi_slot(uint32_t channel) noexcept {
    return channel == 2 || channel == 3 ? channel ^ 1u : channel;
}

constexpr uint32_t subframe(int32_t sample, uint32_t frame, unsigned slot, uint8_t iec_rate,
                            uint8_t word_length) noexcept {
    const audio_transport::ChannelStatus status{{0x04, 0, 0, iec_rate, word_length}};
    const auto part = audio_transport::encode_subframe(sample, status, frame, slot == 0);
    return part.bits | mai_tag(part.preamble);
}
#endif

using AudioInfoFrame = audio_image::Image;

constexpr AudioInfoFrame info_frame(uint32_t channels) noexcept {
    AudioInfoFrame words{};
    (void)audio_image::encode(hdmi_packets::lpcm_frame(channels).bytes, words);
    return words;
}
static_assert([] {
    for (auto channels : hdmi_packets::kLpcmChannels)
        if (info_frame(channels).words[0] == 0) return false;
    return true;
}());

using DmaControlBlock = audio_transport::Dma4Block;

#ifdef PECTIN_CPP_REFERENCE
constexpr bool dma_block(uint64_t samples, uint64_t block, uint64_t fifo, uint32_t dreq,
                         uint32_t bytes, DmaControlBlock &out, bool int_enable = false) noexcept {
    // Pi 5 allocation and DMA cursor limits are narrower than the descriptor fields.
    constexpr uint64_t limit = 1ULL << 36;
    if (samples > limit - bytes || block > limit - sizeof(out) ||
        (samples >> 32) != ((samples + bytes) >> 32)) return false;
    return audio_transport::build_dma4_ring(samples, block, fifo, bytes, dreq, out, int_enable);
}
#endif

} // namespace pectin::hdmi_audio

#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-audio/native/format.hpp"
#endif
