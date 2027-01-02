#pragma once

#include "cyw43455_control.hpp"

namespace pectin::wifi::native {

inline constexpr size_t kCardCapabilityBytes = 0x1c;
inline constexpr uint32_t kMessageCountryChanged = 0x0b;
inline constexpr uint32_t kMessageLinkQuality = 0x27;
inline constexpr size_t kLinkQualityBytes = 0x250;
inline constexpr uint32_t kMessageDriverAvailable = 0x37;
inline constexpr size_t kDriverAvailabilityBytes = 0xf8;
inline constexpr uint32_t kMessageDeauthDisassoc = 0xcb;
inline constexpr size_t kDeauthDisassocBytes = 20;
inline constexpr uint32_t kMessageAssocComplete = 0xd3;
inline constexpr size_t kAssocEventBytes = 28;
inline constexpr uint32_t kMessageSetSsidComplete = 0xd4;
inline constexpr size_t kSetSsidEventBytes = 20;
inline constexpr uint32_t kMessageConnectComplete = 0xd5;
inline constexpr size_t kConnectCompleteBytes = 164;
inline constexpr uint32_t kMessageLinkStatusInd = 0xd8;
inline constexpr size_t kLinkStatusIndBytes = 16;
inline constexpr size_t kChannelDataBytes = 16;
inline constexpr size_t kRateDataBytes = 24;
inline constexpr size_t kCipherKeyBytes = 148;

// The firmware's nrate word, decoded like 26B131 AppleBCMWLANCore::getMCS_VHT, getMCS, getNSS and getGUARD_INTERVAL.
struct RateDetails {
    enum class Kind : uint8_t { Legacy, Ht, Vht } kind;
    uint8_t mcs;
    uint8_t streams;
    uint16_t width_mhz;
    uint16_t guard_ns;
};

// 26B131 AppleBCMWLANCore::getRSSI writes 52 bytes and reports version 1.
// The single-measurement path returns the same dBm at offsets 0x0c and 0x1c.
inline constexpr size_t kRssiBytes = 52;

struct LinkQuality {
    int16_t rssi;
    int16_t noise;
    uint32_t tx_packets; // Packets since the previous report.
    uint32_t rx_packets;
};

static_assert(sizeof(RateDetails) == 8 && alignof(RateDetails) == 2);
static_assert(offsetof(RateDetails, kind) == 0 && offsetof(RateDetails, mcs) == 1);
static_assert(offsetof(RateDetails, streams) == 2 && offsetof(RateDetails, width_mhz) == 4);
static_assert(offsetof(RateDetails, guard_ns) == 6);
static_assert(sizeof(LinkQuality) == 12 && alignof(LinkQuality) == 4);
static_assert(offsetof(LinkQuality, rssi) == 0 && offsetof(LinkQuality, noise) == 2);
static_assert(offsetof(LinkQuality, tx_packets) == 4 && offsetof(LinkQuality, rx_packets) == 8);
static_assert(kCardCapabilityBytes == 28 && kAssocEventBytes == 28 && kSetSsidEventBytes == 20);
static_assert(kConnectCompleteBytes == 164 && kLinkStatusIndBytes == 16 && kDeauthDisassocBytes == 20);
static_assert(kChannelDataBytes == 16 && kRateDataBytes == 24 && kDriverAvailabilityBytes == 248);
static_assert(kRssiBytes == 52 && kLinkQualityBytes == 592);

extern "C" {
bool pectin_wifi_regulatory_country(const uint8_t *, char *) noexcept;
bool pectin_wifi_bss_info(uint8_t *, const uint8_t *beacon, size_t len, int16_t rssi, int16_t noise) noexcept;
void pectin_wifi_traffic_counters(uint8_t *, uint64_t tx, uint64_t rx, uint64_t now_usec) noexcept;
void pectin_wifi_extended_bss_info(uint8_t *, uint16_t chanspec, const uint8_t *rsn, size_t len) noexcept;
bool pectin_wifi_card_capabilities(uint8_t *, size_t) noexcept;
void pectin_wifi_assoc_event(uint8_t *, uint16_t, uint16_t, bool, const uint8_t *) noexcept;
void pectin_wifi_set_ssid_event(uint8_t *, uint16_t, uint16_t, const uint8_t *) noexcept;
void pectin_wifi_connect_event(uint8_t *, uint16_t, uint16_t, const uint8_t *) noexcept;
void pectin_wifi_link_status(uint8_t *, const uint8_t *, bool, uint32_t) noexcept;
void pectin_wifi_deauth_event(uint8_t *, uint16_t, const uint8_t *, bool) noexcept;
bool pectin_wifi_channel_data(uint8_t *, uint32_t, uint32_t) noexcept;
void pectin_wifi_rate_data(uint8_t *, uint32_t) noexcept;
RateDetails pectin_wifi_decode_nrate(uint32_t) noexcept;
void pectin_wifi_mcs(uint8_t *, const RateDetails *) noexcept;
void pectin_wifi_vht_mcs(uint8_t *, const RateDetails *) noexcept;
void pectin_wifi_availability(uint8_t *, bool, uint32_t) noexcept;
bool pectin_wifi_rssi(uint8_t *, size_t, int16_t) noexcept;
bool pectin_wifi_link_quality(uint8_t *, const LinkQuality *) noexcept;
}

inline bool write_card_capabilities(uint8_t *destination, size_t capacity) noexcept {
    return pectin_wifi_card_capabilities(destination, capacity);
}

inline void write_assoc_event(uint8_t (&destination)[kAssocEventBytes], uint16_t status, uint16_t reason,
                              bool is_assoc, const uint8_t *bssid) noexcept {
    pectin_wifi_assoc_event(destination, status, reason, is_assoc, bssid);
}

inline void write_set_ssid_event(uint8_t (&destination)[kSetSsidEventBytes], uint16_t status, uint16_t reason,
                                 const uint8_t *bssid) noexcept {
    pectin_wifi_set_ssid_event(destination, status, reason, bssid);
}

inline void write_connect_complete_event(uint8_t (&destination)[kConnectCompleteBytes], uint16_t status,
                                         uint16_t reason, const uint8_t *bssid) noexcept {
    pectin_wifi_connect_event(destination, status, reason, bssid);
}

inline void write_link_status_ind(uint8_t (&destination)[kLinkStatusIndBytes],
                                  const uint8_t *bssid, bool link_up, uint32_t reason) noexcept {
    pectin_wifi_link_status(destination, bssid, link_up, reason);
}

inline void write_deauth_disassoc_event(uint8_t (&destination)[kDeauthDisassocBytes], uint16_t reason,
                                        const uint8_t *bssid, bool is_deauth) noexcept {
    pectin_wifi_deauth_event(destination, reason, bssid, is_deauth);
}

inline bool write_channel_data(uint8_t *destination, size_t capacity, uint32_t channel, uint32_t flags) noexcept {
    return destination && capacity >= kChannelDataBytes && pectin_wifi_channel_data(destination, channel, flags);
}

inline bool write_rate_data(uint8_t *destination, size_t capacity, uint32_t mbps) noexcept {
    if (!destination || capacity < kRateDataBytes) return false;
    pectin_wifi_rate_data(destination, mbps);
    return true;
}

inline RateDetails decode_nrate(uint32_t word) noexcept {
    return pectin_wifi_decode_nrate(word);
}

inline void write_mcs_data(uint8_t (&data)[8], const RateDetails &rate) noexcept {
    pectin_wifi_mcs(data, &rate);
}

inline void write_vht_mcs_data(uint8_t (&data)[20], const RateDetails &rate) noexcept {
    pectin_wifi_vht_mcs(data, &rate);
}

inline void write_driver_availability(uint8_t (&destination)[kDriverAvailabilityBytes],
                                      bool available, uint32_t reason) noexcept {
    pectin_wifi_availability(destination, available, reason);
}

inline bool write_rssi(uint8_t *destination, size_t capacity, int16_t dbm) noexcept {
    return pectin_wifi_rssi(destination, capacity, dbm);
}

inline bool write_link_quality(uint8_t (&destination)[kLinkQualityBytes], const LinkQuality &link) noexcept {
    return pectin_wifi_link_quality(destination, &link);
}

} // namespace pectin::wifi::native
