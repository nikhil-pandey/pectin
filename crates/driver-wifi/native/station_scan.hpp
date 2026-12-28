#pragma once
#include <stddef.h>

namespace pectin::wifi {

static_assert(kEscanV1Bytes == 72 && kEscanV2Bytes == 80 && kEscanTargetedBytes == 1240);
static_assert(kEscanMaxChannels == 400 && kEscanMaxSsids == 10 && kEscanSsidBytes == 36);
static_assert(sizeof(ByteView) == 16 && alignof(ByteView) == 8);
static_assert(offsetof(ByteView, bytes) == 0 && offsetof(ByteView, count) == 8);
static_assert(sizeof(BdcFrame) == 24 && alignof(BdcFrame) == 8);
static_assert(offsetof(BdcFrame, ethernet) == 0 && offsetof(BdcFrame, interface) == 16);
static_assert(offsetof(BdcFrame, priority) == 17);
static_assert(sizeof(FirmwareEvent) == 40 && alignof(FirmwareEvent) == 8);
static_assert(offsetof(FirmwareEvent, type) == 0 && offsetof(FirmwareEvent, status) == 4);
static_assert(offsetof(FirmwareEvent, reason) == 8 && offsetof(FirmwareEvent, flags) == 12);
static_assert(offsetof(FirmwareEvent, interface) == 14 && offsetof(FirmwareEvent, bsscfg) == 15);
static_assert(offsetof(FirmwareEvent, peer) == 16 && offsetof(FirmwareEvent, payload) == 24);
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

// Each successful parse borrows the original receive buffer. The radio worker
// finishes delivery before the next read. A failed parse leaves its output alone.
extern "C" {
bool pectin_wifi_parse_bdc(ByteView, BdcFrame *) noexcept;
bool pectin_wifi_parse_firmware_event(ByteView, FirmwareEvent *) noexcept;
bool pectin_wifi_parse_bss(ByteView, bool escan, uint16_t sync_id, ScanBss *) noexcept;
unsigned pectin_wifi_pack_escan(uint8_t *, bool version2, uint16_t sync_id, const EscanTarget *) noexcept;
bool pectin_wifi_valid_ies(ByteView) noexcept;
}

inline bool parse_bdc(ByteView frame, BdcFrame &out) noexcept {
    return pectin_wifi_parse_bdc(frame, &out);
}

inline bool parse_firmware_event(ByteView frame, FirmwareEvent &out) noexcept {
    return pectin_wifi_parse_firmware_event(frame, &out);
}

inline unsigned passive_escan(uint8_t (&request)[kEscanV2Bytes], bool version2, uint16_t sync_id) noexcept {
    return pectin_wifi_pack_escan(request, version2, sync_id, nullptr);
}

inline unsigned targeted_escan(uint8_t (&request)[kEscanTargetedBytes], bool version2,
                               uint16_t sync_id, const EscanTarget &target) noexcept {
    return pectin_wifi_pack_escan(request, version2, sync_id, &target);
}

inline bool valid_ies(ByteView ies) noexcept {
    return pectin_wifi_valid_ies(ies);
}

inline bool parse_bss_info(ByteView record, ScanBss &out) noexcept {
    return pectin_wifi_parse_bss(record, false, 0, &out);
}

inline bool parse_scan_bss(ByteView payload, uint16_t sync_id, ScanBss &out) noexcept {
    return pectin_wifi_parse_bss(payload, true, sync_id, &out);
}

} // namespace pectin::wifi
