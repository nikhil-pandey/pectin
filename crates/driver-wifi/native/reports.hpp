#pragma once

#include "cyw43455_control.hpp"

namespace pectin::wifi::native {

inline constexpr size_t kCardCapabilityBytes = 0x1c;
inline constexpr uint32_t kMessageDriverAvailable = 0x37;
inline constexpr size_t kDriverAvailabilityBytes = 0xf8;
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
static_assert(kCardCapabilityBytes == 28 && kRssiBytes == 52);
static_assert(kChannelDataBytes == 16 && kRateDataBytes == 24 && kDriverAvailabilityBytes == 248);

extern "C" {
bool pectin_wifi_regulatory_country(const uint8_t *, char *) noexcept;
bool pectin_wifi_bss_info(uint8_t *, const uint8_t *beacon, size_t len, int16_t rssi, int16_t noise) noexcept;
void pectin_wifi_traffic_counters(uint8_t *, uint64_t tx, uint64_t rx, uint64_t now_usec) noexcept;
void pectin_wifi_extended_bss_info(uint8_t *, uint16_t chanspec, const uint8_t *rsn, size_t len) noexcept;
bool pectin_wifi_card_capabilities(uint8_t *, size_t) noexcept;
bool pectin_wifi_channel_data(uint8_t *, uint32_t, uint32_t) noexcept;
void pectin_wifi_rate_data(uint8_t *, uint32_t) noexcept;
RateDetails pectin_wifi_decode_nrate(uint32_t) noexcept;
void pectin_wifi_mcs(uint8_t *, const RateDetails *) noexcept;
void pectin_wifi_vht_mcs(uint8_t *, const RateDetails *) noexcept;
void pectin_wifi_availability(uint8_t *, bool, uint32_t) noexcept;
bool pectin_wifi_rssi(uint8_t *, size_t, int16_t) noexcept;
}

inline bool write_card_capabilities(uint8_t *destination, size_t capacity) noexcept {
    return pectin_wifi_card_capabilities(destination, capacity);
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

} // namespace pectin::wifi::native
