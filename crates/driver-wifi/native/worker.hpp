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

struct StationEndpoint;

struct WorkerActivity {
    uint64_t tx, rx;
    uint64_t reported_us, reported_tx, reported_rx, last_telemetry_us;
};

static_assert(sizeof(FailedJoin) == 8 && alignof(FailedJoin) == 1);
static_assert(offsetof(FailedJoin, connect_complete) == 0 && offsetof(FailedJoin, associated) == 1);
static_assert(offsetof(FailedJoin, saved) == 2 && offsetof(FailedJoin, retries) == 3);
static_assert(offsetof(FailedJoin, radio_up) == 4 && offsetof(FailedJoin, leave) == 5);
static_assert(offsetof(FailedJoin, abort) == 6 && offsetof(FailedJoin, requested) == 7);
static_assert(sizeof(WorkerActivity) == 48 && alignof(WorkerActivity) == 8);
static_assert(offsetof(WorkerActivity, tx) == 0 && offsetof(WorkerActivity, rx) == 8);
static_assert(offsetof(WorkerActivity, reported_us) == 16 && offsetof(WorkerActivity, reported_tx) == 24);
static_assert(offsetof(WorkerActivity, reported_rx) == 32 && offsetof(WorkerActivity, last_telemetry_us) == 40);
static_assert(static_cast<unsigned>(ControlLink::Station::Joining) == 1 &&
              static_cast<unsigned>(ControlLink::Station::Associated) == 2 &&
              static_cast<unsigned>(ControlLink::Station::Connected) == 3);
static_assert(static_cast<unsigned>(ControlLink::TxRing::Idle) == 0 &&
              static_cast<unsigned>(ControlLink::TxRing::More) == 1 &&
              static_cast<unsigned>(ControlLink::TxRing::Retry) == 2);

extern "C" JoinSource pectin_wifi_join_source(bool requested, bool associated, bool connected,
                                              bool pending_retry, bool saved, bool radio_up) noexcept;
extern "C" JoinFailure pectin_wifi_join_failure(FailedJoin) noexcept;
extern "C" void pectin_wifi_finish_pass(LinkWorker, StationEndpoint *, WorkerActivity *, sdio::Dat1View,
                                        ControlLink::TxRing, bool rx_more, bool retry_pending) noexcept;

} // namespace pectin::wifi::native
