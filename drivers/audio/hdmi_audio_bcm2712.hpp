#pragma once

#include "hdmi_sink.hpp"

#include <stddef.h>
#include <stdint.h>

namespace pectin::hdmi_audio {

using hdmi_packets::LpcmRates;

struct StreamFormat {
    uint32_t hz;
    uint8_t channels, bits;

    constexpr bool operator==(const StreamFormat &) const = default;
};

bool enabled() noexcept;
void capture_boot_sink(uint32_t port, const uint8_t *edid, size_t length, uint32_t hvs_version,
                       const char *monitor) noexcept;
const char *controller_compatible() noexcept;
const char *sink_name() noexcept;
// What the monitor lists and the video mode leaves room for. Fails without an active link.
bool offered_rates(LpcmRates &out) noexcept;
// Called after a new monitor or video mode is ready.
void set_sink_callback(void (*cb)(void *) noexcept, void *ctx) noexcept;
void invalidate_link() noexcept;
void reconnect_sink(uint32_t port, const uint8_t *edid, size_t length) noexcept;
void register_device() noexcept;

bool prepare() noexcept;
void set_wrap_callback(void (*cb)(void *, uint64_t) noexcept, void *ctx) noexcept;
bool irq_active() noexcept;
bool start(const StreamFormat &format) noexcept;
// stop requires a settled packet. The engine asks only whether transport stopped.
bool stop() noexcept;
bool stop_transport() noexcept;
bool link_ok() noexcept;
bool link_clock_unchanged() noexcept;
bool dma_frame(uint32_t &frame) noexcept;
void log_transport_state(bool hdmi_active) noexcept;
// The IOAudioFamily callbacks validate the range and format before publication.
struct AudioFormat;
void clip_frames(const void *mix, void *pcm, uint32_t first, uint32_t count, const AudioFormat &format,
                 uint32_t &applied, uint32_t target) noexcept;
void erase_frames(uint32_t first, uint32_t count) noexcept;

} // namespace pectin::hdmi_audio
