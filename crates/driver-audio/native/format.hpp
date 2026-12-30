#pragma once

#include <stddef.h>
#include <stdint.h>

// hdmi_audio_format.hpp supplies the shared stream types and the seven
// compile-time rate records used by both the audio driver and its checks.
namespace pectin::hdmi_audio {

struct Subframe {
    uint32_t slot, word;
};

struct StreamMode {
    uint32_t rm, reference, post, vco, horizontal_a, horizontal_b, depth;
};

enum class StreamStatus : uint32_t { ready = 0, unavailable = 1, clock = 2 };
struct StreamPlan {
    StreamWords words;
    uint32_t tmds, divider, pcm, thresholds;
    AudioInfoFrame info;
    uint8_t iec_rate, word_length;
};
struct DmaRoute {
    uint32_t dreq, config;
};

// The audio readback in stream.rs uses the display driver's Q9.22 policy.
static_assert(hdmi_phy::reference == 0x2036 && hdmi_phy::post == 9 && kPcmType == (2u << 16));
static_assert(hdmi_clock::reference_hz == 54'000'000 && hdmi_clock::policy.scale == (1u << 22));
static_assert(hdmi_clock::policy.count_mask == 0x7fffffff && hdmi_clock::policy.count_tag == (1u << 31));
static_assert(hdmi_clock::divider_mask == 0x3ff && hdmi_clock::policy.divider_bias == (1u << 10));
static_assert(hdmi_clock::divisor_scale == 5 && hdmi_clock::policy.lower_hz == 4'000'000'000 &&
              hdmi_clock::policy.upper_hz == 6'000'000'000);
static_assert(hdmi_clock::policy.min_pixel_hz == 25'000'000 && hdmi_clock::policy.max_pixel_hz == 600'000'000);
static_assert(sizeof(StreamMode) == 28 && alignof(StreamMode) == 4);
static_assert(offsetof(StreamMode, rm) == 0 && offsetof(StreamMode, reference) == 4);
static_assert(offsetof(StreamMode, post) == 8 && offsetof(StreamMode, vco) == 12);
static_assert(offsetof(StreamMode, horizontal_a) == 16 && offsetof(StreamMode, horizontal_b) == 20);
static_assert(offsetof(StreamMode, depth) == 24);
static_assert(sizeof(StreamPlan) == 80 && alignof(StreamPlan) == 4);
static_assert(offsetof(StreamPlan, words) == 0 && offsetof(StreamPlan, tmds) == 24);
static_assert(offsetof(StreamPlan, divider) == 28 && offsetof(StreamPlan, pcm) == 32);
static_assert(offsetof(StreamPlan, thresholds) == 36 && offsetof(StreamPlan, info) == 40);
static_assert(offsetof(StreamPlan, iec_rate) == 76 && offsetof(StreamPlan, word_length) == 77);
static_assert(sizeof(DmaRoute) == 8 && alignof(DmaRoute) == 4);
static_assert(offsetof(DmaRoute, dreq) == 0 && offsetof(DmaRoute, config) == 4);
static_assert(sizeof(StreamFormat) == 8 && alignof(StreamFormat) == 4);
static_assert(offsetof(StreamFormat, channels) == 4 && offsetof(StreamFormat, bits) == 5);
static_assert(sizeof(StreamWords) == 24 && alignof(StreamWords) == 4);
static_assert(offsetof(StreamWords, config) == 4 && offsetof(StreamWords, mapping) == 8);
static_assert(offsetof(StreamWords, packet) == 12 && offsetof(StreamWords, recovery_n) == 16);
static_assert(offsetof(StreamWords, cts) == 20);
static_assert(sizeof(PcmRate) == 16 && alignof(PcmRate) == 4);
static_assert(offsetof(PcmRate, mai_divider) == 4 && offsetof(PcmRate, cta_bit) == 8);
static_assert(offsetof(PcmRate, mai_code) == 9 && offsetof(PcmRate, iec_code) == 10);
static_assert(offsetof(PcmRate, n) == 12 && sizeof(kPcmRates) == 112);
static_assert(sizeof(Subframe) == 8 && alignof(Subframe) == 4 && offsetof(Subframe, word) == 4);
static_assert(sizeof(DmaControlBlock) == 32 && alignof(DmaControlBlock) == 32);
static_assert(kBlockFrames == 192 && kRingFrames == 12288);

extern "C" {
const PcmRate *pectin_audio_supported_format(const PcmRate *, LpcmRates, StreamFormat) noexcept;
StreamFormat pectin_audio_default_format(const PcmRate *, LpcmRates) noexcept;
LpcmRates pectin_audio_fitting_rates(const PcmRate *, LpcmRates, uint32_t packets) noexcept;
uint32_t pectin_audio_packets_per_second(uint32_t tmds, uint32_t a, uint32_t b, uint32_t depth) noexcept;
bool pectin_audio_fits_link(uint32_t channels, uint32_t hz, uint32_t packets) noexcept;
LpcmRates pectin_audio_offered_rates(const PcmRate *, LpcmRates, StreamMode) noexcept;
StreamStatus pectin_audio_plan(const PcmRate *, LpcmRates, StreamMode, StreamFormat,
                               uint32_t revision, StreamPlan *) noexcept;
DmaRoute pectin_audio_dma_route(uint32_t port, uint32_t revision, uint32_t request) noexcept;
Subframe pectin_audio_subframe(int32_t sample, uint32_t frame, uint32_t channel, uint8_t rate, uint8_t length) noexcept;
bool pectin_audio_dma_block(uint64_t samples, uint64_t block, uint64_t fifo, uint32_t request,
                            uint32_t bytes, bool interrupt, uint32_t *words) noexcept;
uint32_t pectin_audio_dma_frame(uint32_t source, uint32_t info, uint64_t base, uint8_t channels) noexcept;
}

inline const PcmRate *supported_format(const LpcmRates &sink, const StreamFormat &format) noexcept {
    return pectin_audio_supported_format(kPcmRates, sink, format);
}

inline StreamFormat default_format(const LpcmRates &sink) noexcept {
    return pectin_audio_default_format(kPcmRates, sink);
}

inline uint32_t packets_per_second(uint32_t tmds, uint32_t a, uint32_t b, uint32_t depth) noexcept {
    return pectin_audio_packets_per_second(tmds, a, b, depth);
}

inline bool fits_link(uint32_t channels, uint32_t hz, uint32_t packets) noexcept {
    return pectin_audio_fits_link(channels, hz, packets);
}

inline LpcmRates fitting_rates(LpcmRates sink, uint32_t packets) noexcept {
    return pectin_audio_fitting_rates(kPcmRates, sink, packets);
}

inline bool dma_block(uint64_t samples, uint64_t block, uint64_t fifo, uint32_t dreq,
                      uint32_t bytes, DmaControlBlock &out, bool int_enable = false) noexcept {
    return pectin_audio_dma_block(samples, block, fifo, dreq, bytes, int_enable, out.words);
}

} // namespace pectin::hdmi_audio
