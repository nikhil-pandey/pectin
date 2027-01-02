#pragma once

#include "cyw43455_control.hpp"
#include <stddef.h>

namespace pectin::wifi {

inline constexpr uint8_t kSdpcmControlChannel = 0;
inline constexpr uint8_t kSdpcmEventChannel = 1;

inline constexpr uint32_t kEscanEvent = 69;
inline constexpr uint32_t kEventSuccess = 0;
inline constexpr uint32_t kEventPartial = 8;
inline constexpr unsigned kEscanV1Bytes = 72;
inline constexpr unsigned kEscanV2Bytes = 80;

constexpr uint16_t load_le16(const uint8_t *bytes) noexcept {
    return static_cast<uint16_t>(bytes[0] | (static_cast<uint16_t>(bytes[1]) << 8));
}

constexpr uint16_t net_u16(const uint8_t *bytes) noexcept {
    return static_cast<uint16_t>((static_cast<uint16_t>(bytes[0]) << 8) | bytes[1]);
}

struct ByteView {
    const uint8_t *bytes;
    size_t count;
};

inline constexpr unsigned kEscanMaxChannels = 400;
inline constexpr unsigned kEscanMaxSsids = 10;
inline constexpr unsigned kEscanSsidBytes = 36;
inline constexpr unsigned kEscanTargetedBytes = kEscanV2Bytes +
    kEscanMaxChannels * sizeof(uint16_t) + kEscanMaxSsids * kEscanSsidBytes;

struct EscanTarget {
    bool active;
    const uint16_t *channels;
    unsigned channel_count;
    const ByteView *ssids;
    unsigned ssid_count;
};

struct ScanBss {
    uint8_t bssid[6];
    uint16_t chanspec;
    uint8_t control_channel;
    int16_t rssi;
    int8_t phy_noise;
    int16_t snr;
    uint8_t firmware_flags;
    uint16_t beacon_interval;
    uint16_t capability;
    ByteView ssid;
    ByteView information_elements;
};

static_assert(kEscanV1Bytes == 72 && kEscanV2Bytes == 80 && kEscanTargetedBytes == 1240);
static_assert(kEscanMaxChannels == 400 && kEscanMaxSsids == 10 && kEscanSsidBytes == 36);
static_assert(sizeof(ByteView) == 16 && alignof(ByteView) == 8);
static_assert(offsetof(ByteView, bytes) == 0 && offsetof(ByteView, count) == 8);
static_assert(sizeof(EscanTarget) == 40 && alignof(EscanTarget) == 8);
static_assert(offsetof(EscanTarget, active) == 0 && offsetof(EscanTarget, channels) == 8);
static_assert(offsetof(EscanTarget, channel_count) == 16 && offsetof(EscanTarget, ssids) == 24);
static_assert(offsetof(EscanTarget, ssid_count) == 32);
static_assert(sizeof(ScanBss) == 56 && alignof(ScanBss) == 8);
static_assert(offsetof(ScanBss, bssid) == 0 && offsetof(ScanBss, chanspec) == 6);
static_assert(offsetof(ScanBss, control_channel) == 8 && offsetof(ScanBss, rssi) == 10);
static_assert(offsetof(ScanBss, phy_noise) == 12 && offsetof(ScanBss, snr) == 14);
static_assert(offsetof(ScanBss, firmware_flags) == 16 && offsetof(ScanBss, beacon_interval) == 18);
static_assert(offsetof(ScanBss, capability) == 20 && offsetof(ScanBss, ssid) == 24);
static_assert(offsetof(ScanBss, information_elements) == 40);

} // namespace pectin::wifi
