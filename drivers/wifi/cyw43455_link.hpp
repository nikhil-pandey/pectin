#pragma once

#include "cyw43455_firmware.hpp"
#include "cyw43455_scan.hpp"
#include "cyw43455_station.hpp"
#include "sdio_bcm2712_dat1.hpp"

namespace pectin::wifi {
namespace native { struct WclJoinPlan; struct FirmwareScanChannels; }

// The worker owns both SDIO records and all three buffers through
// destruction. A restart reconstructs the link after its backplane.
struct LinkMailbox {
    uint32_t core{};
    bool global_flow{}, drain{}, halted{};
};

struct LinkFlow {
    uint8_t sequence{}, credit = 4, priority{};
};

struct LinkTransport {
    sdio::HostStorage *host;
    CardStorage *card;
    uint8_t *tx{}, *rx{}, *glom{};
    LinkMailbox mailbox{};
    LinkFlow flow{};
    uint16_t request{};
    uint32_t firmware_status{};
    bool nrate_refused{};
};

static_assert(kSdpcmRxMaximum == 2048 && kSdpcmGlomFrames == 64);
static_assert(kSdpcmFirstRead == 64 && kSdpcmControlChannel == 0 && kSdpcmGlomChannel == 3);
static_assert(kControlRxMaximum == 2112 && kControlFrameMax == 2560 && kSdpcmGlomMaximum == 32768);
static_assert(sizeof(LinkTransport) == 64 && alignof(LinkTransport) == 8);
static_assert(offsetof(LinkTransport, host) == 0 && offsetof(LinkTransport, card) == 8);
static_assert(offsetof(LinkTransport, tx) == 16 && offsetof(LinkTransport, rx) == 24);
static_assert(offsetof(LinkTransport, glom) == 32 && offsetof(LinkTransport, mailbox) == 40);
static_assert(sizeof(LinkMailbox) == 8 && alignof(LinkMailbox) == 4);
static_assert(offsetof(LinkMailbox, core) == 0 && offsetof(LinkMailbox, global_flow) == 4);
static_assert(offsetof(LinkMailbox, drain) == 5 && offsetof(LinkMailbox, halted) == 6);

static_assert(offsetof(LinkTransport, flow) == 48 && sizeof(LinkFlow) == 3 && alignof(LinkFlow) == 1);
static_assert(offsetof(LinkFlow, sequence) == 0 && offsetof(LinkFlow, credit) == 1 && offsetof(LinkFlow, priority) == 2);
static_assert(offsetof(LinkTransport, request) == 52 && offsetof(LinkTransport, firmware_status) == 56);
static_assert(offsetof(LinkTransport, nrate_refused) == 60);
static_assert(kSdpcmHeader == 12 && kBcdcHeader == 16 && kControlPayloadMax == 2048);
static_assert(kStationFrameMax == 1514 && kStationFrameHead == 16 && kSdioF2Block == 512);
static_assert(sdpcm_round_block(kStationFrameHead + kStationFrameMax) == 1536);

extern "C" bool pectin_wifi_link_ready(LinkTransport *, uint32_t core) noexcept;
extern "C" void pectin_wifi_link_close(LinkTransport *) noexcept;

struct LinkWorker;

class ControlLink {
public:
    explicit ControlLink(Backplane &bus) noexcept : transport{&bus.host_.state_, &bus.card_} {}
    ~ControlLink();
    ControlLink(const ControlLink &) = delete;
    ControlLink &operator=(const ControlLink &) = delete;

    LinkTransport transport;
    enum class Station : uint8_t { Idle, Joining, Associated, Connected, Roaming, Failed };
    enum class Tx : uint8_t { Sent, Blocked, Failed };
    enum class TxRing : uint8_t { Idle, More, Retry };
    // Sends queued packets. A scan holds the radio worker for seconds and calls this in between.
    using ServiceTxRing = TxRing (*)(void *) noexcept;
    using ReceiveData = void (*)(void *, ByteView);
    using ExternalAuth = void (*)(void *, unsigned, ByteView);
    using RoamStarted = void (*)(void *);
    // Called on the radio worker. ScanBss views borrow the receive buffer until callback return.
    using ScanReport = void (*)(void *, const ScanBss &);
#if PECTIN_WIFI_NATIVE_RUNTIME
    using JoinTarget = native::WclJoinPlan;
#else
    // The diagnostic station joins without a target. The hosted link
    // model supplies synthetic channels and independent ranking hooks.
    using CandidateRank = uint32_t (*)(void *, const ScanBss &) noexcept;
    struct JoinTarget {
        const uint16_t *channels;
        unsigned channel_count;
        CandidateRank rank = nullptr;
        ScanReport report = nullptr;
        void *context = nullptr;
    };
#endif
    struct ScanCompletion {
        bool received;
        uint32_t firmware_status;
    };
    struct ScanState {
        ScanReport report{};
        void *context{};
        uint16_t id = 0x1233;
        bool pending{};
        uint32_t status{}, reports{}, invalid{};
        int16_t strongest_rssi = -128;
        uint16_t strongest_chanspec{};
    };
    struct Association {
        uint8_t bssid[6]{}, roam_peer[6]{};
        unsigned generation{};
        bool sae_started{}, open{}, fw_supplicant{}, deauth = true;
        uint16_t reason{};
        uint8_t ssid[32];
        bool pairwise{};
        uint8_t groups{};
        unsigned ssid_bytes{}, mgmt_id{};
    };
    struct Events {
#if defined(PECTIN_WIFI_NATIVE_RUNTIME)
        ReceiveData input{};
#else
        // The hosted worker delivers directly to its Rust traffic record.
        bool input{};
#endif
        ExternalAuth auth{};
        RoamStarted roam{};
        ServiceTxRing service{};
        void *context{};
        Station phase = Station::Idle;
        bool sae{};
        unsigned sae_logs{};
        ScanState scan{};
        Association association;
    };
    Events state{};
    void send_during_scans(ServiceTxRing service) noexcept { state.service = service; }
    bool join_personal(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid, StationBss &bss, bool sae) noexcept;
    bool join_native(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid, StationBss &bss, bool sae,
                     bool open, const uint8_t *pmk, unsigned pmk_len, bool pmk_passphrase,
                     JoinTarget *target = nullptr) noexcept;
    unsigned association_rsn(uint8_t *out, uint8_t *rsnxe, unsigned &rsnxe_bytes) noexcept;
    bool confirm_wpa2_roam(StationBss &bss, uint8_t *request_rsn, unsigned &request_bytes) noexcept;
    const uint8_t *eapol_peer() const noexcept {
        return state.phase == Station::Roaming ? state.association.roam_peer : state.association.bssid;
    }
    const uint8_t *bssid() const noexcept { return state.association.bssid; }
    unsigned association_generation() const noexcept { return state.association.generation; }
    bool fw_supplicant() const noexcept { return state.association.fw_supplicant; }
    ByteView last_assoc_rsn() const noexcept { return {assoc_rsn_, assoc_rsn_len_}; }
    uint32_t last_join_fail_step() const noexcept { return last_join_fail_step_; }
    uint16_t last_disconnect_reason() const noexcept { return state.association.reason; }
    bool last_disconnect_deauth() const noexcept { return state.association.deauth; }
    LinkWorker worker() noexcept;
    bool has_rx_pending() const noexcept { return transport.mailbox.drain; }
    Station station() const noexcept { return state.phase; }
    bool iovar(uint32_t command, const char *name, uint8_t *data, uint32_t bytes, bool allow_short = false) noexcept {
        return exchange(command, command == kSetIovar, name, data, bytes, allow_short);
    }

private:
    bool exchange(uint32_t command, bool set, const char *name, uint8_t *data,
                  uint32_t bytes, bool allow_short, ByteView selector = {}, uint32_t *read_bytes = nullptr) noexcept;
    bool enable_sae_events() noexcept;
    void log_sae_configuration() noexcept;
    bool station_iovar(const char *name, uint32_t value) noexcept;
    uint8_t assoc_rsn_[kRsnIeMax]{};
    size_t assoc_rsn_len_ = 0;
    uint32_t last_join_fail_step_ = 0;
};

struct LinkWorker {
    LinkTransport *transport;
    ControlLink::Events *events;
};

inline LinkWorker ControlLink::worker() noexcept { return {&transport, &state}; }

static_assert(sizeof(LinkWorker) == 16 && alignof(LinkWorker) == 8);
static_assert(offsetof(LinkWorker, transport) == 0 && offsetof(LinkWorker, events) == 8);
static_assert(sizeof(ControlLink::Events) == 152 && alignof(ControlLink::Events) == 8);
static_assert(offsetof(ControlLink::Events, input) == 0 && offsetof(ControlLink::Events, auth) == 8);
static_assert(offsetof(ControlLink::Events, roam) == 16 && offsetof(ControlLink::Events, service) == 24);
static_assert(offsetof(ControlLink::Events, context) == 32 && offsetof(ControlLink::Events, phase) == 40);
static_assert(offsetof(ControlLink::Events, sae) == 41 && offsetof(ControlLink::Events, sae_logs) == 44);
static_assert(offsetof(ControlLink::Events, scan) == 48 && offsetof(ControlLink::Events, association) == 88);
static_assert(sizeof(ControlLink::Association) == 64 && alignof(ControlLink::Association) == 4);
static_assert(offsetof(ControlLink::Association, bssid) == 0 && offsetof(ControlLink::Association, roam_peer) == 6);
static_assert(offsetof(ControlLink::Association, generation) == 12 && offsetof(ControlLink::Association, sae_started) == 16);
static_assert(offsetof(ControlLink::Association, open) == 17 && offsetof(ControlLink::Association, fw_supplicant) == 18);
static_assert(offsetof(ControlLink::Association, deauth) == 19 && offsetof(ControlLink::Association, reason) == 20);
static_assert(offsetof(ControlLink::Association, ssid) == 22 && offsetof(ControlLink::Association, ssid_bytes) == 56);
static_assert(offsetof(ControlLink::Association, pairwise) == 54 && offsetof(ControlLink::Association, groups) == 55);
static_assert(offsetof(ControlLink::Association, mgmt_id) == 60);
static_assert(kSupKeyedStatus == 6 && kEventPartial == 8 && unsigned(ControlLink::Station::Roaming) == 4);
static_assert(sizeof(ControlLink::ScanState) == 40 && alignof(ControlLink::ScanState) == 8);
static_assert(offsetof(ControlLink::ScanState, report) == 0 && offsetof(ControlLink::ScanState, context) == 8);
static_assert(offsetof(ControlLink::ScanState, id) == 16 && offsetof(ControlLink::ScanState, pending) == 18);
static_assert(offsetof(ControlLink::ScanState, status) == 20 && offsetof(ControlLink::ScanState, reports) == 24);
static_assert(offsetof(ControlLink::ScanState, invalid) == 28 && offsetof(ControlLink::ScanState, strongest_rssi) == 32);
static_assert(offsetof(ControlLink::ScanState, strongest_chanspec) == 34);
static_assert(kGetIovar == 262 && kSetIovar == 263 && kSetSsidEvent == 0 && kDeauthEvent == 5);
static_assert(kDeauthIndEvent == 6 && kDisassocIndEvent == 12 && kLinkEvent == 16 && kRoamEvent == 19);
static_assert(kSdpcmDataChannel == 2 && kSdpcmEventChannel == 1 && unsigned(ControlLink::Station::Failed) == 5);
static_assert(kPskSupEvent == 46 && unsigned(ControlLink::Station::Idle) == 0);
static_assert(kEscanEvent == 69 && kEventSuccess == 0 && kEscanTargetedBytes == 1240);
static_assert(unsigned(ControlLink::TxRing::Idle) == 0 && unsigned(ControlLink::TxRing::More) == 1);
static_assert(unsigned(ControlLink::TxRing::Retry) == 2 && sizeof(ControlLink::TxRing) == 1);
static_assert(sizeof(ControlLink::ScanCompletion) == 8 && alignof(ControlLink::ScanCompletion) == 4);
static_assert(offsetof(ControlLink::ScanCompletion, received) == 0);
static_assert(offsetof(ControlLink::ScanCompletion, firmware_status) == 4);
extern "C" bool pectin_wifi_link_scan(LinkWorker, sdio::Dat1View, ControlLink::ScanReport, void *,
                                      ControlLink::ScanCompletion *, const EscanTarget *) noexcept;
extern "C" bool pectin_wifi_link_service(LinkWorker) noexcept;
extern "C" bool pectin_wifi_link_set_ccmp_key(LinkWorker, bool pairwise, unsigned index,
                                              const uint8_t *key, const uint8_t *rsc) noexcept;
extern "C" bool pectin_wifi_link_clear_keys(LinkWorker) noexcept;
extern "C" bool pectin_wifi_link_authorize(ControlLink::Events *) noexcept;
extern "C" bool pectin_wifi_link_disconnect(LinkWorker) noexcept;
extern "C" bool pectin_wifi_link_send_sae(LinkWorker, ByteView, const StationBss *) noexcept;
extern "C" bool pectin_wifi_link_finish_sae(LinkWorker, const uint8_t *pmkid) noexcept;
extern "C" bool pectin_wifi_link_read_rssi(LinkWorker, int16_t *dbm) noexcept;
extern "C" bool pectin_wifi_link_read_noise(LinkWorker, int16_t *dbm) noexcept;
extern "C" bool pectin_wifi_link_read_rate(LinkWorker, uint32_t *mbps) noexcept;
extern "C" bool pectin_wifi_link_read_nrate(LinkWorker, uint32_t *word) noexcept;
extern "C" bool pectin_wifi_link_read_chanspec(LinkWorker, uint16_t *chanspec) noexcept;
extern "C" bool pectin_wifi_link_read_bssid(LinkWorker, uint8_t *current) noexcept;
// The firmware still holds the association, so it received a beacon within its beacon timeout.
extern "C" bool pectin_wifi_link_confirms_peer(LinkWorker) noexcept;
extern "C" void pectin_wifi_link_log_current_peer(LinkWorker) noexcept;
extern "C" bool pectin_wifi_link_set_country(LinkWorker, const char *country) noexcept;
extern "C" bool pectin_wifi_link_set_cur_etheraddr(LinkWorker, const uint8_t *mac) noexcept;
extern "C" bool pectin_wifi_link_set_radio_power(LinkWorker, bool on) noexcept;
extern "C" void pectin_wifi_link_channels(LinkWorker, native::FirmwareScanChannels *) noexcept;
extern "C" bool pectin_wifi_link_prepare(LinkWorker, ControlLink::ReceiveData, ControlLink::ExternalAuth,
                                         ControlLink::RoamStarted, void *) noexcept;

static_assert(unsigned(ControlLink::Station::Joining) == 1 && unsigned(ControlLink::Station::Associated) == 2 &&
              unsigned(ControlLink::Station::Connected) == 3 && sizeof(ControlLink::Station) == 1);
static_assert(unsigned(ControlLink::Tx::Sent) == 0 && unsigned(ControlLink::Tx::Blocked) == 1 &&
              unsigned(ControlLink::Tx::Failed) == 2 && sizeof(ControlLink::Tx) == 1);
extern "C" ControlLink::Tx pectin_wifi_link_send(LinkTransport *, ControlLink::Station, ByteView,
                                                 AccessCategory = AccessCategory::BestEffort) noexcept;
extern "C" bool pectin_wifi_link_blocked(const LinkTransport *, AccessCategory) noexcept;

} // namespace pectin::wifi
