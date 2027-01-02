#pragma once

namespace pectin::wifi {

static_assert(kStationFrameHead == 16 && kWsecKeyBytes == 164 && kSaeFrameMax == 512);
static_assert(kExtendedEventBytes == 25 && kExtAuthRequest == 187 && kExtAuthFrame == 188 && kExtAuthTxStatus == 189);
static_assert(static_cast<unsigned>(AccessCategory::BestEffort) == 0 &&
              static_cast<unsigned>(AccessCategory::Background) == 1 &&
              static_cast<unsigned>(AccessCategory::Video) == 2 && static_cast<unsigned>(AccessCategory::Voice) == 3);
static_assert(kRsnxeMax == 17 && kRsnIeMax == 257);
static_assert(sizeof(StationBss) == 290 && alignof(StationBss) == 2);
static_assert(offsetof(StationBss, bssid) == 0 && offsetof(StationBss, chanspec) == 6);
static_assert(offsetof(StationBss, rssi) == 8 && offsetof(StationBss, rsn_bytes) == 10);
static_assert(offsetof(StationBss, channel) == 12 && offsetof(StationBss, sae_h2e) == 13);
static_assert(offsetof(StationBss, rsnxe_bytes) == 14 && offsetof(StationBss, rsnxe) == 15);
static_assert(offsetof(StationBss, rsn) == 32);

// The worker lends initialized input bytes and separate command storage for
// each call.
extern "C" {
bool pectin_wifi_matches_bssid(const uint8_t *, const uint8_t *) noexcept;
uint64_t pectin_wifi_mac_number(const uint8_t *) noexcept;
bool pectin_wifi_eapol_frame(ByteView) noexcept;
bool pectin_wifi_router_country(ByteView, char *) noexcept;
bool pectin_wifi_dhcp_frame(ByteView) noexcept;

}

inline bool unicast_bssid(const uint8_t *bssid) noexcept {
    return pectin_wifi_matches_bssid(kAnyBssid, bssid);
}

inline bool matches_bssid(const uint8_t *wanted, const uint8_t *reported) noexcept {
    return pectin_wifi_matches_bssid(wanted, reported);
}

inline uint64_t mac_number(const uint8_t *mac) noexcept {
    return pectin_wifi_mac_number(mac);
}

inline bool eapol_frame(ByteView frame) noexcept {
    return pectin_wifi_eapol_frame(frame);
}

inline bool router_country(ByteView ies, char (&code)[3]) noexcept {
    return pectin_wifi_router_country(ies, code);
}

inline bool dhcp_frame(ByteView frame) noexcept {
    return pectin_wifi_dhcp_frame(frame);
}

} // namespace pectin::wifi
