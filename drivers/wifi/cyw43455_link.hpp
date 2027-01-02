#pragma once

#include "cyw43455_firmware.hpp"
#include "cyw43455_scan.hpp"
#include "cyw43455_station.hpp"
#include "sdio_bcm2712_dat1.hpp"

namespace pectin::wifi {
namespace native { struct WclJoinPlan; }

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
static_assert(kSdpcmHeader == 12 && kBcdcHeader == 16 && kControlPayloadMax == 2048);
static_assert(kStationFrameMax == 1514 && kStationFrameHead == 16 && kSdioF2Block == 512);
static_assert(sdpcm_round_block(kStationFrameHead + kStationFrameMax) == 1536);

extern "C" bool pectin_wifi_link_ready(LinkTransport *, uint32_t core) noexcept;
extern "C" void pectin_wifi_link_close(LinkTransport *) noexcept;

class ControlLink;
struct LinkWorker {
    LinkTransport *transport;
    ControlLink *owner;
    void (*dispatch)(ControlLink *, ByteView, unsigned) noexcept;
};

static_assert(sizeof(LinkWorker) == 24 && alignof(LinkWorker) == 8);
static_assert(offsetof(LinkWorker, transport) == 0 && offsetof(LinkWorker, owner) == 8);
static_assert(offsetof(LinkWorker, dispatch) == 16);
extern "C" bool pectin_wifi_link_service(LinkWorker) noexcept;

class ControlLink {
public:
    explicit ControlLink(Backplane &bus) noexcept : transport{&bus.host_.state_, &bus.card_}, bus_(bus) {}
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
    ByteView read_chanspecs(uint8_t *data, uint32_t capacity) noexcept;
    bool read_channel_info(uint16_t chanspec, uint32_t &info) noexcept;
    bool prepare_station(ReceiveData receive, ExternalAuth auth, RoamStarted roam, void *context) noexcept;
    void send_during_scans(ServiceTxRing service) noexcept { service_tx_ring_ = service; }
    bool join_personal(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid, StationBss &bss, bool sae) noexcept;
    bool join_native(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid, StationBss &bss, bool sae,
                     bool open, const uint8_t *pmk, unsigned pmk_len, bool pmk_passphrase,
                     JoinTarget *target = nullptr) noexcept;
    bool set_cur_etheraddr(const uint8_t mac[6]) noexcept;
    bool set_pmk(const uint8_t *pmk, unsigned len, bool passphrase) noexcept;
    bool send_sae(ByteView frame, const StationBss &bss) noexcept;
    bool finish_sae(const uint8_t *pmkid) noexcept;
    unsigned association_rsn(uint8_t *out, uint8_t *rsnxe, unsigned &rsnxe_bytes) noexcept;
    bool set_ccmp_key(bool pairwise, unsigned index, const uint8_t *key, const uint8_t *rsc) noexcept;
    bool clear_keys() noexcept;
    bool authorize() noexcept;
    bool confirm_wpa2_roam(StationBss &bss, uint8_t *request_rsn, unsigned &request_bytes) noexcept;
    const uint8_t *eapol_peer() const noexcept { return station_ == Station::Roaming ? roam_peer_ : bssid_; }
    const uint8_t *bssid() const noexcept { return bssid_; }
    unsigned association_generation() const noexcept { return association_generation_; }
    bool fw_supplicant() const noexcept { return fw_supplicant_; }
    ByteView last_assoc_rsn() const noexcept { return {assoc_rsn_, assoc_rsn_len_}; }
    uint32_t last_join_fail_step() const noexcept { return last_join_fail_step_; }
    uint16_t last_disconnect_reason() const noexcept { return last_disconnect_reason_; }
    bool last_disconnect_deauth() const noexcept { return last_disconnect_deauth_; }
    bool read_rssi(int16_t &dbm) noexcept;
    // The firmware still holds the association, so it received a beacon within its beacon timeout.
    bool confirms_peer() noexcept;
    bool read_noise(int16_t &dbm) noexcept;
    bool read_rate(uint32_t &mbps) noexcept;
    bool read_nrate(uint32_t &word) noexcept;
    bool read_chanspec(uint16_t &chanspec) noexcept;
    bool set_country(const char country[3]) noexcept;
    bool set_radio_power(bool on) noexcept;
    void log_current_peer() noexcept;
    bool disconnect() noexcept;
    LinkWorker worker() noexcept { return {&transport, this, dispatch}; }
    bool has_rx_pending() const noexcept { return transport.mailbox.drain; }
    Station station() const noexcept { return station_; }
    bool iovar(uint32_t command, const char *name, uint8_t *data, uint32_t bytes, bool allow_short = false) noexcept {
        return exchange(command, command == kSetIovar, name, data, bytes, allow_short);
    }
    bool passive_scan(sdio::Dat1Interrupt *dat1, ScanReport report = nullptr, void *context = nullptr,
                      ScanCompletion *completion = nullptr) noexcept {
        return scan(dat1, report, context, completion, nullptr);
    }
    bool scan(sdio::Dat1Interrupt *dat1, ScanReport report, void *context, ScanCompletion *completion,
              const EscanTarget *target) noexcept;

private:
    bool exchange(uint32_t command, bool set, const char *name, uint8_t *data,
                  uint32_t bytes, bool allow_short, ByteView selector = {}, uint32_t *read_bytes = nullptr) noexcept;
    static void dispatch(ControlLink *, ByteView body, unsigned channel) noexcept;
    void receive_event(ByteView body) noexcept;
    Backplane &bus_;
    bool enable_sae_events() noexcept;
    void log_sae_configuration() noexcept;
    bool station_iovar(const char *name, uint32_t value) noexcept;
    bool read_bssid(uint8_t *current) noexcept;
    void station_event(const FirmwareEvent &event) noexcept;
    ReceiveData input_ = nullptr;
    ExternalAuth external_auth_ = nullptr;
    RoamStarted roam_started_ = nullptr;
    ServiceTxRing service_tx_ring_ = nullptr;
    void *input_context_ = nullptr;
    Station station_ = Station::Idle;
    uint8_t bssid_[6]{};
    uint8_t roam_peer_[6]{};
    unsigned association_generation_ = 0;
    bool sae_ = false, sae_started_ = false;
    bool open_ = false, fw_supplicant_ = false;
    uint8_t assoc_rsn_[kRsnIeMax]{};
    size_t assoc_rsn_len_ = 0;
    uint32_t last_join_fail_step_ = 0;
    uint16_t last_disconnect_reason_ = 0;
    bool last_disconnect_deauth_ = true;
    unsigned sae_event_logs_ = 0;
    uint8_t station_ssid_[32];
    unsigned station_ssid_bytes_ = 0;
    uint32_t mgmt_id_ = 0;
    bool pairwise_key_ = false;
    bool nrate_refused_ = false;
    uint8_t group_keys_ = 0;
    ScanReport scan_report_ = nullptr;
    void *scan_context_ = nullptr;
    uint16_t scan_id_ = 0x1233;
    bool scan_pending_ = false;
    uint32_t scan_status_ = 0;
    unsigned scan_reports_ = 0;
    unsigned scan_invalid_ = 0;
    int16_t strongest_rssi_ = -128;
    uint16_t strongest_chanspec_ = 0;

};

static_assert(unsigned(ControlLink::Station::Joining) == 1 && unsigned(ControlLink::Station::Associated) == 2 &&
              unsigned(ControlLink::Station::Connected) == 3 && sizeof(ControlLink::Station) == 1);
static_assert(unsigned(ControlLink::Tx::Sent) == 0 && unsigned(ControlLink::Tx::Blocked) == 1 &&
              unsigned(ControlLink::Tx::Failed) == 2 && sizeof(ControlLink::Tx) == 1);
extern "C" ControlLink::Tx pectin_wifi_link_send(LinkTransport *, ControlLink::Station, ByteView,
                                                 AccessCategory = AccessCategory::BestEffort) noexcept;
extern "C" bool pectin_wifi_link_blocked(const LinkTransport *, AccessCategory) noexcept;

} // namespace pectin::wifi
