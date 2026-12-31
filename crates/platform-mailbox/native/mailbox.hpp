#pragma once
#include "vc_mailbox.hpp"
#include "../../platform-mailbox-channel/native/channel.hpp"

namespace pectin::mbox::clock_policy { struct Range; }

namespace pectin::mbox::property {

// A locked sender borrows a ready mailbox whose lock is already held by
// this thread. An ordinary sender takes the lock separately for each request.
struct Sender {
    const Channel *channel;
    bool locked;
    bool operator()(uint32_t *words, uint32_t count) const noexcept;
};

static_assert(sizeof(Sender) == 16 && alignof(Sender) == 8);
static_assert(offsetof(Sender, channel) == 0 && offsetof(Sender, locked) == 8);
static_assert(sizeof(DisplaySettings) == 24 && alignof(DisplaySettings) == 4);
static_assert(offsetof(DisplaySettings, width) == 0 && offsetof(DisplaySettings, height) == 4);
static_assert(offsetof(DisplaySettings, depth) == 8 && offsetof(DisplaySettings, pitch) == 12);
static_assert(offsetof(DisplaySettings, virtual_width) == 16 && offsetof(DisplaySettings, virtual_height) == 20);
static_assert(sizeof(FramebufferInfo) == 32 && alignof(FramebufferInfo) == 8);
static_assert(offsetof(FramebufferInfo, phys_addr) == 0 && offsetof(FramebufferInfo, size) == 8);
static_assert(offsetof(FramebufferInfo, width) == 12 && offsetof(FramebufferInfo, height) == 16);
static_assert(offsetof(FramebufferInfo, virtual_height) == 20);
static_assert(offsetof(FramebufferInfo, pitch) == 24 && offsetof(FramebufferInfo, depth) == 28);
static_assert(sizeof(FbAllocDiag) == 48 && alignof(FbAllocDiag) == 4);
static_assert(offsetof(FbAllocDiag, req_w) == 0 && offsetof(FbAllocDiag, req_h) == 4);
static_assert(offsetof(FbAllocDiag, double_buffer) == 8 && offsetof(FbAllocDiag, call_ok) == 12);
static_assert(offsetof(FbAllocDiag, msg_code) == 16 && offsetof(FbAllocDiag, phys_rc) == 20);
static_assert(offsetof(FbAllocDiag, phys_w) == 24 && offsetof(FbAllocDiag, phys_h) == 28);
static_assert(offsetof(FbAllocDiag, alloc_rc) == 32 && offsetof(FbAllocDiag, alloc_base) == 36);
static_assert(offsetof(FbAllocDiag, alloc_size) == 40 && offsetof(FbAllocDiag, pitch) == 44);
static_assert(kClkM2mc == 13 && kClkPixelBvb == 14 && kClkDisp == 16);

static_assert(sizeof(bool) == 1 && alignof(bool) == 1);
struct DecoderClocks {
    uint32_t clock, result, initial, enabled, last, initial_rate, last_rate, measured;
};
static_assert(sizeof(DecoderClocks) == 32 && alignof(DecoderClocks) == 4);
static_assert(offsetof(DecoderClocks, clock) == 0 && offsetof(DecoderClocks, result) == 4);
static_assert(offsetof(DecoderClocks, initial) == 8 && offsetof(DecoderClocks, enabled) == 12);
static_assert(offsetof(DecoderClocks, last) == 16 && offsetof(DecoderClocks, initial_rate) == 20);
static_assert(offsetof(DecoderClocks, last_rate) == 24 && offsetof(DecoderClocks, measured) == 28);

struct Startup {
    uint32_t arm, measured, v3d, core, emmc, temperature, maximum, throttled;
};
static_assert(sizeof(Startup) == 32 && alignof(Startup) == 4);
static_assert(offsetof(Startup, arm) == 0 && offsetof(Startup, measured) == 4);
static_assert(offsetof(Startup, v3d) == 8 && offsetof(Startup, core) == 12);
static_assert(offsetof(Startup, emmc) == 16 && offsetof(Startup, temperature) == 20);
static_assert(offsetof(Startup, maximum) == 24 && offsetof(Startup, throttled) == 28);
static_assert(sizeof(Telemetry) == 36 && alignof(Telemetry) == 4);
static_assert(offsetof(Telemetry, board_rev) == 0 && offsetof(Telemetry, arm_cur_hz) == 4);
static_assert(offsetof(Telemetry, arm_meas_hz) == 8 && offsetof(Telemetry, arm_max_hz) == 12);
static_assert(offsetof(Telemetry, v3d_cur_hz) == 16 && offsetof(Telemetry, v3d_meas_hz) == 20);
static_assert(offsetof(Telemetry, v3d_max_hz) == 24 && offsetof(Telemetry, temp_millic) == 28);
static_assert(offsetof(Telemetry, throttled) == 32);

extern "C" {
Startup pectin_mailbox_probe(Sender, uint32_t *revision, clock_policy::Range *arm,
                             clock_policy::Range *v3d, uint32_t *core_max) noexcept;
void pectin_mailbox_telemetry(Sender, bool ready, uint32_t revision, uint32_t arm_max,
                              uint32_t v3d_max, Telemetry *) noexcept;
bool pectin_mailbox_clock(Sender, uint32_t tag, uint32_t id, uint32_t value,
                          uint32_t skip_turbo, uint32_t *out) noexcept;
bool pectin_mailbox_temperature(Sender, uint32_t avs, uint32_t *out) noexcept;
bool pectin_mailbox_thermal_transition(Sender, uint32_t avs, bool *thermal,
                                       uint32_t *temperature, bool *hot) noexcept;
bool pectin_mailbox_decoder_clocks(const Channel *, bool *thermal,
                                   void (*log)(const DecoderClocks *) noexcept) noexcept;
bool pectin_mailbox_exchange(Sender, uint32_t *words, uint32_t count) noexcept;
bool pectin_mailbox_single(Sender, uint32_t *words, uint32_t count, uint32_t tag,
                           uint32_t request_bytes, bool checked) noexcept;
bool pectin_mailbox_display_settings(Sender, uint32_t index, DisplaySettings *) noexcept;
bool pectin_mailbox_board_mac(Sender, uint8_t address[6], uint32_t *response) noexcept;
uint64_t pectin_mailbox_board_serial(Sender) noexcept;
bool pectin_mailbox_command(Sender, const char *input, uint32_t input_len, char *output,
                            uint32_t output_len, uint32_t *status) noexcept;
bool pectin_mailbox_framebuffer(Sender, uint32_t width, uint32_t height, uint32_t depth,
                                bool double_buffer, FramebufferInfo *, FbAllocDiag *) noexcept;
bool pectin_mailbox_blank(Sender, uint32_t index, bool blank) noexcept;
}

inline bool Sender::operator()(uint32_t *words, uint32_t count) const noexcept {
    return pectin_mailbox_exchange(*this, words, count);
}

template<unsigned N> struct Tag;

template<unsigned N>
bool single(Sender send, Tag<N> &tag, bool checked = false) noexcept {
    static_assert(N + 6 <= 1024, "mailbox arena exceeded");
    uint32_t words[N + 6]{};
    for (unsigned i = 0; i < N; ++i) words[5 + i] = tag.data[i];
    const bool ok = pectin_mailbox_single(send, words, N + 6, tag.id, tag.status, checked);
    // Firmware can return partial data on failure. Keep it for diagnostics.
    tag.status = words[4];
    for (unsigned i = 0; i < N; ++i) tag.data[i] = words[5 + i];
    return ok;
}

inline bool framebuffer(Sender send, uint32_t width, uint32_t height, uint32_t depth,
                        bool double_buffer, FramebufferInfo &out, FbAllocDiag &diag) noexcept {
    return pectin_mailbox_framebuffer(send, width, height, depth, double_buffer, &out, &diag);
}

inline bool blank_selected(Sender send_locked, uint32_t index, bool blank) noexcept {
    return pectin_mailbox_blank(send_locked, index, blank);
}

} // namespace pectin::mbox::property
