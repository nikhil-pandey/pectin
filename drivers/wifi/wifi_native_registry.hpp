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

    ControlLink *radio;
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

static_assert(sizeof(StationEndpoint) == 17952 && alignof(StationEndpoint) == 8);
static_assert(offsetof(StationEndpoint, lock) == 8 && offsetof(StationEndpoint, address) == 16);
static_assert(offsetof(StationEndpoint, radio_address) == 22 && offsetof(StationEndpoint, pending_address) == 28);
static_assert(offsetof(StationEndpoint, mac_pending) == 34 && offsetof(StationEndpoint, radio_up) == 36);
static_assert(offsetof(StationEndpoint, power_pending) == 37 && offsetof(StationEndpoint, power_target) == 38);
static_assert(offsetof(StationEndpoint, announce_pending) == 39 && offsetof(StationEndpoint, country_pending) == 40);
static_assert(offsetof(StationEndpoint, pending_country) == 41 && offsetof(StationEndpoint, join_pending) == 46);
static_assert(offsetof(StationEndpoint, associated) == 50 && offsetof(StationEndpoint, connected) == 51);
static_assert(offsetof(StationEndpoint, channels) == 56 && offsetof(StationEndpoint, active_bss) == 1128);
static_assert(offsetof(StationEndpoint, wcl) == 13760 && offsetof(StationEndpoint, pool) == 13784);

extern "C" void pectin_wifi_initial_channels(LinkWorker, StationEndpoint *) noexcept;
extern "C" bool pectin_wifi_service_power(LinkWorker, StationEndpoint *) noexcept;
extern "C" void pectin_wifi_service_country(LinkWorker, StationEndpoint *) noexcept;
extern "C" void pectin_wifi_service_address(LinkWorker, StationEndpoint *) noexcept;

bool start_mac80211_service(StationEndpoint &station) noexcept;
bool publish_mac80211_availability(bool available) noexcept;
void service_mac80211_scan(StationEndpoint &station, sdio::Dat1Interrupt *dat1 = nullptr) noexcept;
void stop_mac80211_requests(StationEndpoint &station) noexcept;

} // namespace pectin::wifi::native
