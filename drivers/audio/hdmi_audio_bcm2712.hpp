#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::uartlog { struct Console; }
namespace pectin::hdmi_packets { struct LpcmRates; }

namespace pectin::hdmi_audio {

using hdmi_packets::LpcmRates;

struct StreamFormat;

bool enabled() noexcept;
void capture_boot_sink(uint32_t port, const uint8_t *edid, size_t length, uint32_t hvs_version,
                       const char *monitor) noexcept;
const char *controller_compatible() noexcept;
const char *sink_name() noexcept;
// What the monitor lists and the video mode leaves room for. Fails without an active link.
bool offered_rates(LpcmRates &out) noexcept;
// The mode setter invalidates the same generation before clearing scanout.
// The boot port is immutable after publication. Read it only for a ready sink.
struct Invalidation {
    uint32_t *state;
    const uint32_t *port;
    const uartlog::Console *console;
};
static_assert(sizeof(Invalidation) == 24 && alignof(Invalidation) == 8);
static_assert(offsetof(Invalidation, state) == 0 && offsetof(Invalidation, port) == 8);
static_assert(offsetof(Invalidation, console) == 16);
extern const Invalidation invalidation;
void invalidate_link() noexcept;
void reconnect_sink(uint32_t port, const uint8_t *edid, size_t length) noexcept;
void register_device() noexcept;

bool prepare() noexcept;
bool irq_active() noexcept;
bool start(const StreamFormat &format) noexcept;
// stop requires a settled packet. The engine asks only whether transport stopped.
bool stop() noexcept;
bool stop_transport() noexcept;
struct Watchdog;
struct TimerTick;
struct Deadline;
Deadline poll_watchdog(Watchdog &watchdog, const TimerTick &tick) noexcept;
uint32_t dma_frame(const Watchdog &watchdog) noexcept;
void log_transport_state(bool hdmi_active) noexcept;
// The callbacks verify buffer identity. Rust checks the range and format.
struct AudioFormat;
bool clip_frames(const void *mix, void *pcm, uint32_t first, uint32_t count, const AudioFormat &format,
                 StreamFormat stream) noexcept;
void erase_frames(uint32_t first, uint32_t count) noexcept;

} // namespace pectin::hdmi_audio
