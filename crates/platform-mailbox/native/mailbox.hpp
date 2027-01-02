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
};

static_assert(sizeof(Sender) == 16 && alignof(Sender) == 8);
static_assert(offsetof(Sender, channel) == 0 && offsetof(Sender, locked) == 8);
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
uint32_t pectin_mailbox_board_revision(Sender) noexcept;
bool pectin_mailbox_board_mac(Sender, uint8_t address[6], uint32_t *response) noexcept;
uint64_t pectin_mailbox_board_serial(Sender) noexcept;
}

} // namespace pectin::mbox::property
