#pragma once

#include <stddef.h>
#include <stdint.h>

// hdmi_audio_format.hpp supplies the shared stream types.
namespace pectin::hdmi_audio {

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
static_assert(bcm2712_resources::dvp_input_hz == 108000000);
static_assert(hdmi_phy::reference == 0x2036 && hdmi_phy::post == 9);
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
static_assert(kMaxDmaBytes == 393216 && kMaxDmaBytes % 32 == 0 && kDescriptorBytes == 32);
static_assert(kBlockFrames == 192 && kRingFrames == 12288);

extern "C" {
bool pectin_audio_supported_format(LpcmRates, StreamFormat) noexcept;
StreamFormat pectin_audio_default_format(LpcmRates) noexcept;
LpcmRates pectin_audio_offered_rates(LpcmRates, StreamMode) noexcept;
StreamStatus pectin_audio_plan(LpcmRates, StreamMode, StreamFormat,
                               uint32_t revision, StreamPlan *) noexcept;
DmaRoute pectin_audio_dma_route(uint32_t port, uint32_t revision, uint32_t request) noexcept;
bool pectin_audio_describe(uint32_t *ring, uint64_t physical, uint64_t fifo, uint32_t request,
                           bool interrupt, const StreamPlan *plan, uint8_t channels) noexcept;
void pectin_audio_write_frame(uint32_t *ring, uint32_t frame, const int32_t *samples) noexcept;
uint32_t pectin_audio_dma_frame(uint32_t source, uint32_t info, uint64_t base) noexcept;
}

} // namespace pectin::hdmi_audio
