#pragma once
#include <stddef.h>

namespace pectin::wifi {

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

// A successful roam query borrows its original firmware record.
extern "C" bool pectin_wifi_parse_bss_info(ByteView, ScanBss *) noexcept;
inline bool parse_bss_info(ByteView record, ScanBss &out) noexcept {
    return pectin_wifi_parse_bss_info(record, &out);
}

} // namespace pectin::wifi
