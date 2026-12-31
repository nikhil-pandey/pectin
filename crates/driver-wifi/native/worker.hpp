#pragma once

#include "cyw43455_link.hpp"
#include <stddef.h>

namespace pectin::wifi::native {

enum class JoinSource : uint8_t { None, New, Replace, Retry };
enum class JoinFailure : uint8_t { Retry, Association, Handshake, LinkLost };

struct FailedJoin {
    bool connect_complete, associated, saved;
    uint8_t retries;
    bool radio_up, leave, abort, requested;
};

struct WorkerSchedule {
    uint16_t interrupt_ms;
    uint8_t poll_up_ms, poll_down_ms;
    uint32_t telemetry_us;
};

static_assert(sizeof(FailedJoin) == 8 && alignof(FailedJoin) == 1);
static_assert(offsetof(FailedJoin, connect_complete) == 0 && offsetof(FailedJoin, associated) == 1);
static_assert(offsetof(FailedJoin, saved) == 2 && offsetof(FailedJoin, retries) == 3);
static_assert(offsetof(FailedJoin, radio_up) == 4 && offsetof(FailedJoin, leave) == 5);
static_assert(offsetof(FailedJoin, abort) == 6 && offsetof(FailedJoin, requested) == 7);
static_assert(sizeof(WorkerSchedule) == 8 && alignof(WorkerSchedule) == 4);
static_assert(offsetof(WorkerSchedule, interrupt_ms) == 0 && offsetof(WorkerSchedule, poll_up_ms) == 2);
static_assert(offsetof(WorkerSchedule, poll_down_ms) == 3 && offsetof(WorkerSchedule, telemetry_us) == 4);
static_assert(static_cast<unsigned>(ControlLink::Station::Joining) == 1 &&
              static_cast<unsigned>(ControlLink::Station::Associated) == 2 &&
              static_cast<unsigned>(ControlLink::Station::Connected) == 3);
static_assert(static_cast<unsigned>(ControlLink::TxRing::Idle) == 0 &&
              static_cast<unsigned>(ControlLink::TxRing::More) == 1 &&
              static_cast<unsigned>(ControlLink::TxRing::Retry) == 2);

extern "C" JoinSource pectin_wifi_join_source(bool requested, bool associated, bool connected,
                                              bool pending_retry, bool saved, bool radio_up) noexcept;
extern "C" JoinFailure pectin_wifi_join_failure(FailedJoin) noexcept;
extern "C" WorkerSchedule pectin_wifi_worker_schedule(ControlLink::Station, ControlLink::TxRing,
                                                       bool rx_more, bool retry_pending) noexcept;

} // namespace pectin::wifi::native
