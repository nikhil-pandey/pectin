#pragma once

#include "wifi_native_registry.hpp"
#include "wpa2.hpp"
#include <stddef.h>

namespace pectin::wifi::native {

enum class JoinSource : uint8_t { None, New, Replace, Retry };
enum class JoinFailure : uint8_t { Retry, Association, Handshake, LinkLost };

struct FailedJoin {
    bool connect_complete, associated, saved;
    uint8_t retries;
    bool radio_up, leave, abort, requested;
};

struct WorkerActivity {
    uint64_t tx, rx;
    uint64_t reported_us, reported_tx, reported_rx, last_telemetry_us;
};

struct WorkerSession {
    Wpa2Supplicant wpa2;
    PendingEapolReply pending_eapol{};
    uint8_t last_join_request[kWclAssociateBytes]{};
    bool have_last_join{};
    bool join_retry_pending{};
    uint8_t join_retries{};
    bool roam_pending{};
    WorkerActivity activity{};
    StationEndpoint endpoint;
    TxService tx_service{};
    DecryptBlock decrypt{};
};

static_assert(sizeof(WorkerSession) == 20712 && alignof(WorkerSession) == 8);
static_assert(offsetof(WorkerSession, wpa2) == 0 && offsetof(WorkerSession, pending_eapol) == 448);
static_assert(offsetof(WorkerSession, last_join_request) == 880 && offsetof(WorkerSession, have_last_join) == 2668);
static_assert(offsetof(WorkerSession, join_retry_pending) == 2669 && offsetof(WorkerSession, join_retries) == 2670);
static_assert(offsetof(WorkerSession, roam_pending) == 2671 && offsetof(WorkerSession, activity) == 2672);
static_assert(offsetof(WorkerSession, endpoint) == 2720 && offsetof(WorkerSession, tx_service) == 20664);
static_assert(offsetof(WorkerSession, decrypt) == 20704);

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

extern "C" bool pectin_wifi_start_firmware(LinkWorker, const IoMapping *, const FirmwareDescriptor *,
                                           WorkerSession *) noexcept;
extern "C" void pectin_wifi_flush_reply(LinkWorker, WorkerSession *) noexcept;
extern "C" void pectin_wifi_confirm_assoc(LinkWorker, WorkerSession *) noexcept;
extern "C" JoinSource pectin_wifi_join_source(bool requested, bool associated, bool connected,
                                              bool pending_retry, bool saved, bool radio_up) noexcept;
extern "C" JoinFailure pectin_wifi_join_failure(FailedJoin) noexcept;
extern "C" void pectin_wifi_finish_pass(LinkWorker, StationEndpoint *, WorkerActivity *, sdio::Dat1View,
                                        ControlLink::TxRing, bool rx_more, bool retry_pending) noexcept;

} // namespace pectin::wifi::native
