#pragma once

#include <stddef.h>
#include <stdint.h>

// hdmi_audio_format.hpp supplies the shared stream types.
namespace pectin::hdmi_audio {

struct StreamMode {
    uint32_t rm, reference, post, vco, horizontal_a, horizontal_b, depth;
};

struct LinkIo {
    const void *hdmi, *mai, *phy, *rate;
    const void *packet, *dma, *clock;
    uint32_t (*generation)() noexcept;
    bool (*valid)(const void *) noexcept;
    uint32_t (*read)(const void *, uint32_t) noexcept;
    void (*write)(const void *, uint32_t, uint32_t) noexcept;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    void (*restore_timeout)(uint32_t) noexcept;
    void (*mai_busy)(uint32_t) noexcept;
};

struct Running {
    uint32_t state, rm, vco, gate_mask;
};

struct Probe {
    uint32_t hotplug, scheduler, config;
    StreamMode mode;
};

static_assert(sizeof(LinkIo) == 120 && alignof(LinkIo) == 8);
static_assert(offsetof(LinkIo, hdmi) == 0 && offsetof(LinkIo, mai) == 8);
static_assert(offsetof(LinkIo, phy) == 16 && offsetof(LinkIo, rate) == 24);
static_assert(offsetof(LinkIo, packet) == 32 && offsetof(LinkIo, dma) == 40);
static_assert(offsetof(LinkIo, clock) == 48 && offsetof(LinkIo, generation) == 56);
static_assert(offsetof(LinkIo, valid) == 64 && offsetof(LinkIo, read) == 72);
static_assert(offsetof(LinkIo, write) == 80 && offsetof(LinkIo, sleep_ms) == 88);
static_assert(offsetof(LinkIo, delay_us) == 96 && offsetof(LinkIo, restore_timeout) == 104);
static_assert(offsetof(LinkIo, mai_busy) == 112);
static_assert(sizeof(Running) == 16 && alignof(Running) == 4);
static_assert(offsetof(Running, state) == 0 && offsetof(Running, rm) == 4);
static_assert(offsetof(Running, vco) == 8 && offsetof(Running, gate_mask) == 12);
static_assert(sizeof(Probe) == 40 && alignof(Probe) == 4);
static_assert(offsetof(Probe, hotplug) == 0 && offsetof(Probe, scheduler) == 4);
static_assert(offsetof(Probe, config) == 8 && offsetof(Probe, mode) == 12);

enum class StreamStatus : uint32_t { ready = 0, unavailable = 1, clock = 2 };
struct StreamPlan {
    StreamWords words;
    uint32_t tmds, divider, pcm, thresholds;
    AudioInfoFrame info;
    uint8_t iec_rate, word_length;
};
struct Slot;
struct DmaFault {
    uint32_t cs, cb, debug;
};

enum class DmaStart : uint32_t { active = 0, cancelled = 1, before_mai = 2, before_dma = 3, timeout = 4 };
static_assert(sizeof(DmaStart) == 4);
static_assert(sizeof(DmaFault) == 12 && alignof(DmaFault) == 4);
static_assert(offsetof(DmaFault, cs) == 0 && offsetof(DmaFault, cb) == 4 && offsetof(DmaFault, debug) == 8);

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
bool pectin_audio_active(const LinkIo *, uint32_t state) noexcept;
bool pectin_audio_clock(const LinkIo *, uint32_t state, uint32_t rm, uint32_t vco) noexcept;
bool pectin_audio_offered_rates(const LinkIo *, uint32_t state, const LpcmRates *, LpcmRates *) noexcept;
bool pectin_audio_probe(const LinkIo *, uint32_t state, Probe *) noexcept;
bool pectin_audio_fault(const LinkIo *, uint32_t state, uint32_t *words) noexcept;
bool pectin_audio_dma_idle(const LinkIo *, DmaFault *) noexcept;
DmaStart pectin_audio_start_dma(const LinkIo *, Running, Slot *, const StreamPlan *, uint64_t physical,
                                uint32_t config, DmaFault *) noexcept;
StreamStatus pectin_audio_plan(LpcmRates, StreamMode, StreamFormat,
                               uint32_t revision, StreamPlan *) noexcept;
DmaRoute pectin_audio_dma_route(uint32_t port, uint32_t revision, uint32_t request) noexcept;
bool pectin_audio_describe(uint32_t *ring, uint64_t physical, uint64_t fifo, uint32_t request,
                           bool interrupt, const StreamPlan *plan, uint8_t channels) noexcept;
void pectin_audio_write_frame(uint32_t *ring, uint32_t frame, const int32_t *samples) noexcept;
uint32_t pectin_audio_dma_frame(const LinkIo *, uint64_t base) noexcept;
}

} // namespace pectin::hdmi_audio
