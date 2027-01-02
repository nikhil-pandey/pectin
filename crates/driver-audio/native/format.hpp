// SPDX-License-Identifier: MIT
// Native layouts and ring dimensions from drivers/audio/hdmi_sink.hpp and
// hdmi_audio_format.hpp at 5dba7249.
#pragma once

#include "bcm2712_resources.hpp"
#include "hdmi_audio_bcm2712.hpp"
#include "hdmi_clock_bcm2712.hpp"

#include <stddef.h>
#include <stdint.h>

namespace pectin { struct IoMapping; }

namespace pectin::platform {
struct StorageOps;
struct UncachedDmaRegion;
}

namespace pectin::hdmi_packets {

// Rates that a sink takes per channel count (2, 6 or 8) and sample size (16, 20 or 24 bits),
// as bits 0..6 in CTA order, 32 through 192 kHz.
struct LpcmRates {
    uint8_t rates[3][3];

    constexpr bool operator==(const LpcmRates&) const = default;
};

static_assert(sizeof(LpcmRates) == 9 && alignof(LpcmRates) == 1);

} // namespace pectin::hdmi_packets

// See Project Malum: https://github.com/Cam396/ProjectMalum/commit/bf11e5c
// See Linux: https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c
namespace pectin::hdmi_audio {

inline constexpr uint32_t kMaxChannels = 8;
inline constexpr uint32_t kBlockFrames = 192;
inline constexpr uint32_t kRingFrames = 64 * kBlockFrames;

struct StreamFormat {
    uint32_t hz;
    uint8_t channels, bits;

    constexpr bool operator==(const StreamFormat &) const = default;
};

struct BootSink {
    uint8_t edid[512];
    size_t length;
    uint32_t port, revision;
    char name[32];
    LpcmRates rates;
};
static_assert(sizeof(BootSink) == 576 && alignof(BootSink) == 8);
static_assert(offsetof(BootSink, edid) == 0 && offsetof(BootSink, length) == 512);
static_assert(offsetof(BootSink, port) == 520 && offsetof(BootSink, revision) == 524);
static_assert(offsetof(BootSink, name) == 528 && offsetof(BootSink, rates) == 560);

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

enum class LogShape : uint32_t {
    plain = 0, word = 1, pair = 2, triple = 3, pcm = 4, started = 5, stream = 6, text = 7, channel = 8,
};
static_assert(sizeof(LogShape) == 4);

struct LinkIo {
    // The host fixture appends its scripted read and write callbacks.
    IoMapping *hdmi, *mai, *phy, *rate;
    IoMapping *packet, *dma, *clock;
    // Aligned sink state, accessed atomically throughout each call.
    uint32_t *generation;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    const uint32_t *port;
    void (*log)(bool uart, const char *format, LogShape, const uint32_t *words, const char *text) noexcept;
    void (*barrier)() noexcept;
    uintptr_t (*map_pages)(uint64_t, uint64_t);
};

struct Running {
    uint32_t state, rm, vco, gate_mask;
};

// The work loop publishes running with release ordering. IRQ and frame
// callbacks acquire it before sampling the active stream.
struct Watchdog {
    uint32_t running, frame, polled;
    uint64_t last_progress, stall_interval;
};

struct TimerTick {
    uint64_t now;
    const uint32_t *hz;
    void *engine;
    void (*timestamp)(void *, uint64_t now, uint64_t elapsed_ns) noexcept;
};

struct Deadline {
    uint32_t interval_ms;
    bool present;
};

static_assert(sizeof(Watchdog) == 32 && alignof(Watchdog) == 8);
static_assert(offsetof(Watchdog, running) == 0 && offsetof(Watchdog, frame) == 4);
static_assert(offsetof(Watchdog, polled) == 8 && offsetof(Watchdog, last_progress) == 16);
static_assert(offsetof(Watchdog, stall_interval) == 24);
static_assert(sizeof(TimerTick) == 32 && alignof(TimerTick) == 8);
static_assert(offsetof(TimerTick, now) == 0 && offsetof(TimerTick, hz) == 8);
static_assert(offsetof(TimerTick, engine) == 16 && offsetof(TimerTick, timestamp) == 24);
static_assert(sizeof(Deadline) == 8 && alignof(Deadline) == 4);
static_assert(offsetof(Deadline, interval_ms) == 0 && offsetof(Deadline, present) == 4);

static_assert(sizeof(uint32_t) == 4 && alignof(uint32_t) == 4);
static_assert(sizeof(LinkIo) == 112 && alignof(LinkIo) == 8);
static_assert(offsetof(LinkIo, hdmi) == 0 && offsetof(LinkIo, mai) == 8);
static_assert(offsetof(LinkIo, phy) == 16 && offsetof(LinkIo, rate) == 24);
static_assert(offsetof(LinkIo, packet) == 32 && offsetof(LinkIo, dma) == 40);
static_assert(offsetof(LinkIo, clock) == 48 && offsetof(LinkIo, generation) == 56);
static_assert(offsetof(LinkIo, sleep_ms) == 64 && offsetof(LinkIo, delay_us) == 72);
static_assert(offsetof(LinkIo, port) == 80 && offsetof(LinkIo, log) == 88);
static_assert(offsetof(LinkIo, barrier) == 96 && offsetof(LinkIo, map_pages) == 104);
static_assert(sizeof(Running) == 16 && alignof(Running) == 4);
static_assert(offsetof(Running, state) == 0 && offsetof(Running, rm) == 4);
static_assert(offsetof(Running, vco) == 8 && offsetof(Running, gate_mask) == 12);

// The display lock serializes all access. Zero initialization is the idle
// session. Only Rust interprets or updates the packet and DMA state.
struct alignas(4) Session {
    uint8_t storage[88];
};
static_assert(sizeof(Session) == 88 && alignof(Session) == 4);

enum class Action : uint32_t { stop = 0, transport = 1 };
static_assert(sizeof(Action) == 4);

struct StartRequest {
    uint32_t state, revision, gate_mask, config;
    StreamFormat format;
    uint64_t physical, fifo;
    uint32_t dreq;
    bool interrupt, ring_valid;
};

static_assert(sizeof(StartRequest) == 48 && alignof(StartRequest) == 8);
static_assert(offsetof(StartRequest, state) == 0 && offsetof(StartRequest, revision) == 4);
static_assert(offsetof(StartRequest, gate_mask) == 8 && offsetof(StartRequest, config) == 12);
static_assert(offsetof(StartRequest, format) == 16 && offsetof(StartRequest, physical) == 24);
static_assert(offsetof(StartRequest, fifo) == 32 && offsetof(StartRequest, dreq) == 40);
static_assert(offsetof(StartRequest, interrupt) == 44 && offsetof(StartRequest, ring_valid) == 45);

struct PortRegisters {
    uint64_t hdmi, mai, packet, clock, phy, rate, fifo;
    uint32_t clock_gate;
};

static_assert(sizeof(PortRegisters) == 64 && alignof(PortRegisters) == 8);
static_assert(offsetof(PortRegisters, hdmi) == 0 && offsetof(PortRegisters, mai) == 8);
static_assert(offsetof(PortRegisters, packet) == 16 && offsetof(PortRegisters, clock) == 24);
static_assert(offsetof(PortRegisters, phy) == 32 && offsetof(PortRegisters, rate) == 40);
static_assert(offsetof(PortRegisters, fifo) == 48 && offsetof(PortRegisters, clock_gate) == 56);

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
static_assert(kBlockFrames == 192 && kRingFrames == 12288);

extern "C" {
AudioFormat pectin_audio_format(StreamFormat) noexcept;
bool pectin_audio_supported_format(LpcmRates, StreamFormat) noexcept;
StreamFormat pectin_audio_default_format(LpcmRates) noexcept;
bool pectin_audio_capture(BootSink *, uint32_t port, uint32_t revision, const uint8_t *edid,
                         size_t length, const char *monitor) noexcept;
void pectin_audio_invalidate(const LinkIo *) noexcept;
bool pectin_audio_reconnect(const LinkIo *, uint32_t port, const uint8_t *edid, size_t length,
                            const uint8_t *saved, const size_t *saved_length,
                            void (*replace)(LpcmRates, const uint8_t *, size_t) noexcept) noexcept;
Deadline pectin_audio_poll(const LinkIo *, const Running *, const uint64_t *base,
                           Watchdog *, const TimerTick *, const bool *irq) noexcept;
bool pectin_audio_offered_rates(const LinkIo *, uint32_t state, const LpcmRates *, LpcmRates *) noexcept;
void pectin_audio_fault(const LinkIo *, bool active, const uint32_t *state) noexcept;
uint32_t pectin_audio_channel(uint32_t state) noexcept;
bool pectin_audio_prepare(const LinkIo *, DmaRoute *, platform::UncachedDmaRegion *,
                          const platform::StorageOps *, uint32_t revision, const PortRegisters *,
                          uint32_t request, bool (*setup_irq)() noexcept) noexcept;
#ifndef PECTIN_HDMI_AUDIO_HOST_TEST
bool pectin_audio_acknowledge(const LinkIo *) noexcept;
#endif
bool pectin_audio_start(const LinkIo *, Running *, Session *, const StartRequest *, const LpcmRates *,
                        uint32_t *ring) noexcept;
bool pectin_audio_finish(const LinkIo *, Running, Session *, uint32_t config, Action) noexcept;
bool pectin_audio_clip(uint32_t *ring, const uint8_t *mix, uint8_t *pcm, uint32_t first, uint32_t count,
                       const AudioFormat *format, StreamFormat stream) noexcept;
void pectin_audio_erase(uint32_t *ring, uint32_t first, uint32_t count) noexcept;
uint32_t pectin_audio_dma_frame(const LinkIo *, const uint64_t *base, const Watchdog *) noexcept;
}

} // namespace pectin::hdmi_audio
