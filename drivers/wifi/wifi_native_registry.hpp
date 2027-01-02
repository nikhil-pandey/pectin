#pragma once

#include "cyw43455_link.hpp"
#include "apple_skywalk.hpp"
#include "apple_wcl.hpp"

namespace pectin::wifi::native {

struct PendingCipherKey {
    uint32_t cipher_type;
    uint32_t key_len;
    uint16_t key_flags;
    uint16_t key_index;
    uint8_t key_data[64];
    uint8_t key_ea[6];
};

struct StationEndpoint {
    static constexpr unsigned kKeyRingSize = 8;

    IOLock *lock;
    uint8_t address[6];
    uint8_t radio_address[6];
    uint8_t pending_address[6];
    bool mac_pending;
    bool accepting;
    bool radio_up;
    bool power_pending;
    bool power_target;
    bool announce_pending;
    bool country_pending;
    char pending_country[3];
    bool scan_pending;
    bool scan_running;
    bool join_pending;
    bool leave_pending;
    bool join_abort_pending;
    bool link_up_done;
    bool associated;
    bool connected;
    bool connect_complete_sent;
    FirmwareScanChannels channels;
    StationBss active_bss;
    uint8_t active_beacon[kWclBeaconBytesMax];
    size_t active_beacon_len;
    uint8_t active_rsn[64];
    size_t active_rsn_len;
    int16_t cached_rssi;
    int16_t cached_noise;
    uint32_t cached_rate_mbps;
    uint32_t cached_nrate;
    uint64_t tx_packets;
    uint64_t rx_packets;
    uint8_t scan_request[kWclScanRequestBytes];
    uint8_t scan_event[kWclBeaconBytesMax];
    uint8_t join_request[kWclAssociateBytes];
    PendingCipherKey key_ring[kKeyRingSize];
    unsigned key_head;
    unsigned key_tail;
    uint8_t cached_pmk[64];
    unsigned cached_pmk_len;
    bool cached_pmk_passphrase;
    WclKernelTarget wcl;
    IOSkywalkPacketBufferPool *pool;
    IOSkywalkRxCompletionQueue *rx;
    IOSkywalkTxCompletionQueue *tx;
    PacketRings tx_rings;
    void (*wake_worker)(void *) noexcept;
    void *wake_context;

    void wake() const noexcept {
        if (wake_worker) wake_worker(wake_context);
    }
};

static_assert(sizeof(StationEndpoint) == 17944 && alignof(StationEndpoint) == 8);
static_assert(offsetof(StationEndpoint, lock) == 0 && offsetof(StationEndpoint, address) == 8);
static_assert(offsetof(StationEndpoint, radio_address) == 14 && offsetof(StationEndpoint, pending_address) == 20);
static_assert(offsetof(StationEndpoint, mac_pending) == 26 && offsetof(StationEndpoint, radio_up) == 28);
static_assert(offsetof(StationEndpoint, power_pending) == 29 && offsetof(StationEndpoint, power_target) == 30);
static_assert(offsetof(StationEndpoint, announce_pending) == 31 && offsetof(StationEndpoint, country_pending) == 32);
static_assert(offsetof(StationEndpoint, pending_country) == 33 && offsetof(StationEndpoint, join_pending) == 38);
static_assert(offsetof(StationEndpoint, associated) == 42 && offsetof(StationEndpoint, connected) == 43);
static_assert(offsetof(StationEndpoint, channels) == 48 && offsetof(StationEndpoint, active_bss) == 1120);
static_assert(offsetof(StationEndpoint, accepting) == 27 && offsetof(StationEndpoint, scan_pending) == 36);
static_assert(offsetof(StationEndpoint, scan_running) == 37 && offsetof(StationEndpoint, cached_noise) == 3610);
static_assert(offsetof(StationEndpoint, cached_rssi) == 3608 && offsetof(StationEndpoint, cached_rate_mbps) == 3612);
static_assert(offsetof(StationEndpoint, cached_nrate) == 3616);
static_assert(offsetof(StationEndpoint, scan_request) == 3640 && offsetof(StationEndpoint, scan_event) == 9096);
static_assert(offsetof(StationEndpoint, join_request) == 11212);
static_assert(static_cast<uint32_t>(kIOReturnBadArgument) == 0xe00002c2u);
static_assert(static_cast<uint32_t>(kIOReturnOffline) == 0xe00002d9u);
static_assert(static_cast<uint32_t>(kIOReturnError) == 0xe00002bcu);
static_assert(offsetof(StationEndpoint, wcl) == 13752 && offsetof(StationEndpoint, pool) == 13776);

extern "C" void pectin_wifi_board_address(const StationEndpoint *, uint8_t *) noexcept;
extern "C" bool pectin_wifi_start_firmware(LinkWorker, const IoMapping *, const FirmwareDescriptor *,
                                           StationEndpoint *, const TxService *, ControlLink::ReceiveData,
                                           ControlLink::RoamStarted, void *) noexcept;
extern "C" bool pectin_wifi_service_power(LinkWorker, StationEndpoint *) noexcept;
extern "C" void pectin_wifi_service_country(LinkWorker, StationEndpoint *) noexcept;
extern "C" void pectin_wifi_service_address(LinkWorker, StationEndpoint *) noexcept;

bool start_mac80211_service(StationEndpoint &station) noexcept;
bool publish_mac80211_availability(bool available) noexcept;
extern "C" void pectin_wifi_service_scan(LinkWorker, StationEndpoint *, sdio::Dat1View) noexcept;
extern "C" void pectin_wifi_stop_requests(StationEndpoint *) noexcept;

} // namespace pectin::wifi::native
