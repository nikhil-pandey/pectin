#pragma once

#include <stddef.h>
#include <stdint.h>

// hdmi_audio_format.hpp supplies the shared stream types.
namespace pectin::hdmi_audio {

// Kernel.framework IOAudioTypes.h, with Darwin ARM64 alignment.
struct AudioFormat {
    uint32_t channels, format, representation;
    uint8_t depth, width, alignment, byte_order, mixable;
    uint32_t driver_tag;
};
static_assert(sizeof(AudioFormat) == 24 && alignof(AudioFormat) == 4);
static_assert(offsetof(AudioFormat, channels) == 0 && offsetof(AudioFormat, format) == 4);
static_assert(offsetof(AudioFormat, representation) == 8 && offsetof(AudioFormat, depth) == 12);
static_assert(offsetof(AudioFormat, width) == 13 && offsetof(AudioFormat, alignment) == 14);
static_assert(offsetof(AudioFormat, byte_order) == 15 && offsetof(AudioFormat, mixable) == 16);
static_assert(offsetof(AudioFormat, driver_tag) == 20);

enum class LogShape : uint32_t { word = 1, pair = 2, stream = 6, channel = 8 };
static_assert(sizeof(LogShape) == 4);

struct LinkIo {
    // The driver lends IoMapping records. The host fixture lends ScriptedMapping records.
    const void *hdmi, *mai, *phy, *rate;
    const void *packet, *dma, *clock;
    // Aligned sink state, accessed atomically throughout each call.
    uint32_t *generation;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    const uint32_t *port;
    void (*log)(bool uart, const char *format, LogShape, const uint32_t *words) noexcept;
    void (*barrier)() noexcept;
};

struct Running {
    uint32_t state, rm, vco, gate_mask;
};

static_assert(sizeof(uint32_t) == 4 && alignof(uint32_t) == 4);
static_assert(sizeof(LinkIo) == 104 && alignof(LinkIo) == 8);
static_assert(offsetof(LinkIo, hdmi) == 0 && offsetof(LinkIo, mai) == 8);
static_assert(offsetof(LinkIo, phy) == 16 && offsetof(LinkIo, rate) == 24);
static_assert(offsetof(LinkIo, packet) == 32 && offsetof(LinkIo, dma) == 40);
static_assert(offsetof(LinkIo, clock) == 48 && offsetof(LinkIo, generation) == 56);
static_assert(offsetof(LinkIo, sleep_ms) == 64 && offsetof(LinkIo, delay_us) == 72);
static_assert(offsetof(LinkIo, port) == 80 && offsetof(LinkIo, log) == 88);
static_assert(offsetof(LinkIo, barrier) == 96);
static_assert(sizeof(Running) == 16 && alignof(Running) == 4);
static_assert(offsetof(Running, state) == 0 && offsetof(Running, rm) == 4);
static_assert(offsetof(Running, vco) == 8 && offsetof(Running, gate_mask) == 12);

struct Session;
struct StartRequest {
    uint32_t state, revision, gate_mask, config;
    StreamFormat format;
    uint64_t physical, fifo;
    uint32_t dreq;
    bool interrupt, ring_valid;
};

struct DmaFault {
    uint32_t cs, cb, debug;
};

struct StartReport {
    uint32_t hotplug, scheduler, tmds;
    DmaFault fault;
};

enum class Start : uint32_t {
    active = 0, cancelled = 1, before_mai = 2, before_dma = 3, timeout = 4,
    sink = 5, inactive = 6, busy = 7, packets_disabled = 8, unavailable = 9, clock = 10, link_changed = 11,
    blocked = 12,
};
static_assert(sizeof(Start) == 4);
static_assert(sizeof(StartRequest) == 48 && alignof(StartRequest) == 8);
static_assert(offsetof(StartRequest, state) == 0 && offsetof(StartRequest, revision) == 4);
static_assert(offsetof(StartRequest, gate_mask) == 8 && offsetof(StartRequest, config) == 12);
static_assert(offsetof(StartRequest, format) == 16 && offsetof(StartRequest, physical) == 24);
static_assert(offsetof(StartRequest, fifo) == 32 && offsetof(StartRequest, dreq) == 40);
static_assert(offsetof(StartRequest, interrupt) == 44 && offsetof(StartRequest, ring_valid) == 45);
static_assert(sizeof(StartReport) == 24 && alignof(StartReport) == 4);
static_assert(offsetof(StartReport, hotplug) == 0 && offsetof(StartReport, scheduler) == 4);
static_assert(offsetof(StartReport, tmds) == 8 && offsetof(StartReport, fault) == 12);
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
static_assert(sizeof(DmaRoute) == 8 && alignof(DmaRoute) == 4);
static_assert(offsetof(DmaRoute, dreq) == 0 && offsetof(DmaRoute, config) == 4);
static_assert(sizeof(StreamFormat) == 8 && alignof(StreamFormat) == 4);
static_assert(offsetof(StreamFormat, channels) == 4 && offsetof(StreamFormat, bits) == 5);
static_assert(kMaxDmaBytes == 393216 && kMaxDmaBytes % 32 == 0 && kDescriptorBytes == 32);
static_assert(kBlockFrames == 192 && kRingFrames == 12288);

extern "C" {
AudioFormat pectin_audio_format(StreamFormat) noexcept;
bool pectin_audio_supported_format(LpcmRates, StreamFormat) noexcept;
StreamFormat pectin_audio_default_format(LpcmRates) noexcept;
bool pectin_audio_active(const LinkIo *, uint32_t state) noexcept;
bool pectin_audio_clock(const LinkIo *, uint32_t state, uint32_t rm, uint32_t vco) noexcept;
bool pectin_audio_offered_rates(const LinkIo *, uint32_t state, const LpcmRates *, LpcmRates *) noexcept;
void pectin_audio_fault(const LinkIo *, bool active, const uint32_t *state) noexcept;
bool pectin_audio_preflight(const LinkIo *) noexcept;
#ifndef PECTIN_HDMI_AUDIO_HOST_TEST
bool pectin_audio_acknowledge(const LinkIo *) noexcept;
#endif
Start pectin_audio_start(const LinkIo *, Running *, Session *, const StartRequest *, const LpcmRates *,
                         uint32_t *ring, StartReport *) noexcept;
DmaRoute pectin_audio_dma_route(uint32_t port, uint32_t revision, uint32_t request) noexcept;
bool pectin_audio_describe(uint32_t *ring, uint64_t physical, uint64_t fifo, uint32_t request,
                           bool interrupt) noexcept;
void pectin_audio_clip(uint32_t *ring, const uint8_t *mix, uint8_t *pcm, uint32_t first, uint32_t count,
                       const AudioFormat *format, uint32_t *applied, uint32_t target) noexcept;
void pectin_audio_erase(uint32_t *ring, uint32_t first, uint32_t count) noexcept;
uint32_t pectin_audio_dma_frame(const LinkIo *, uint64_t base) noexcept;
}

} // namespace pectin::hdmi_audio
