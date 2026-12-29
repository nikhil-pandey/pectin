#pragma once

namespace pectin::wifi {

static_assert(kStationFrameHead == 16 && kWsecKeyBytes == 164 && kSaeFrameMax == 512);
static_assert(kExtendedEventBytes == 25 && kExtAuthRequest == 187 && kExtAuthFrame == 188 && kExtAuthTxStatus == 189);
static_assert(static_cast<unsigned>(SaeRequest::Invalid) == 0 && static_cast<unsigned>(SaeRequest::Start) == 1 &&
              static_cast<unsigned>(SaeRequest::Abort) == 2);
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
// each call. A StationBss destination may have uninitialized rsnxe bytes.
extern "C" {
bool pectin_wifi_matches_bssid(const uint8_t *, const uint8_t *) noexcept;
void pectin_wifi_pack_sae_events(uint8_t *, const uint8_t *) noexcept;
uint64_t pectin_wifi_mac_number(const uint8_t *) noexcept;
unsigned pectin_wifi_parse_sae_request(ByteView, ByteView, const uint8_t *) noexcept;
bool pectin_wifi_eapol_frame(ByteView) noexcept;
ByteView pectin_wifi_find_ie(ByteView, uint8_t) noexcept;
bool pectin_wifi_router_country(ByteView, char *) noexcept;
bool pectin_wifi_dhcp_frame(ByteView) noexcept;
bool pectin_wifi_rsn_personal(ByteView, bool) noexcept;
bool pectin_wifi_matches_personal_network(const ScanBss *, ByteView, const uint8_t *, const uint8_t *) noexcept;
bool pectin_wifi_hidden_ssid(ByteView) noexcept;
void pectin_wifi_copy_personal_bss(const ScanBss *, ByteView rsn, StationBss *) noexcept;
bool pectin_wifi_select_personal_bss(const ScanBss *, uint32_t rank, bool found, uint32_t selected_rank,
                                     bool open, bool sae, StationBss *) noexcept;
uint16_t pectin_wifi_station_join_chanspec(uint16_t, uint8_t) noexcept;
void pectin_wifi_pack_station_join(uint8_t *, ByteView, const uint8_t *, uint16_t, uint8_t) noexcept;
ByteView pectin_wifi_sae_event_body(ByteView) noexcept;
void pectin_wifi_pack_sae_tx(uint8_t *, ByteView, const uint8_t *, uint8_t, uint32_t) noexcept;
void pectin_wifi_pack_sae_result(uint8_t *, ByteView, const uint8_t *, const uint8_t *) noexcept;
void pectin_wifi_pack_ccmp_key(uint8_t *, const uint8_t *, unsigned, const uint8_t *, const uint8_t *) noexcept;
bool pectin_wifi_flow_stopped(uint8_t, uint8_t) noexcept;
void pectin_wifi_pack_station_data(uint8_t *, uint16_t, uint8_t, uint8_t) noexcept;
}

inline bool unicast_bssid(const uint8_t *bssid) noexcept {
    return pectin_wifi_matches_bssid(kAnyBssid, bssid);
}

inline bool matches_bssid(const uint8_t *wanted, const uint8_t *reported) noexcept {
    return pectin_wifi_matches_bssid(wanted, reported);
}

inline void pack_sae_events(uint8_t (&request)[4 + kExtendedEventBytes], const uint8_t (&legacy)[16]) noexcept {
    pectin_wifi_pack_sae_events(request, legacy);
}

inline uint64_t mac_number(const uint8_t *mac) noexcept {
    return pectin_wifi_mac_number(mac);
}

inline SaeRequest parse_sae_request(ByteView payload, ByteView ssid, const uint8_t *bssid) noexcept {
    return static_cast<SaeRequest>(pectin_wifi_parse_sae_request(payload, ssid, bssid));
}

inline bool eapol_frame(ByteView frame) noexcept {
    return pectin_wifi_eapol_frame(frame);
}

inline ByteView find_ie(ByteView ies, uint8_t id) noexcept {
    return pectin_wifi_find_ie(ies, id);
}

inline bool router_country(ByteView ies, char (&code)[3]) noexcept {
    return pectin_wifi_router_country(ies, code);
}

inline bool dhcp_frame(ByteView frame) noexcept {
    return pectin_wifi_dhcp_frame(frame);
}

inline bool rsn_personal(ByteView element, bool sae) noexcept {
    return pectin_wifi_rsn_personal(element, sae);
}

inline bool matches_personal_network(const ScanBss &bss, ByteView ssid, const uint8_t *peer) noexcept {
    return pectin_wifi_matches_personal_network(&bss, ssid, peer, nullptr);
}

inline bool hidden_ssid(ByteView ssid) noexcept {
    return pectin_wifi_hidden_ssid(ssid);
}

inline bool validate_wpa2_roam(const ScanBss &bss, ByteView ssid, const uint8_t *indicated_peer,
                               const uint8_t *firmware_peer) noexcept {
    // A null peer selects the initial join path, which cannot validate a roam.
    return firmware_peer && pectin_wifi_matches_personal_network(&bss, ssid, indicated_peer, firmware_peer);
}

inline uint16_t station_join_chanspec(const StationBss &bss) noexcept {
    return pectin_wifi_station_join_chanspec(bss.chanspec, bss.channel);
}

inline void pack_station_join(uint8_t (&join)[70], ByteView ssid, const StationBss &bss) noexcept {
    pectin_wifi_pack_station_join(join, ssid, bss.bssid, bss.chanspec, bss.channel);
}

inline ByteView sae_event_body(ByteView payload) noexcept {
    return pectin_wifi_sae_event_body(payload);
}

inline void pack_sae_tx(uint8_t *command, ByteView body, const StationBss &bss, uint32_t id) noexcept {
    pectin_wifi_pack_sae_tx(command, body, bss.bssid, bss.channel, id);
}

inline void pack_sae_result(uint8_t (&command)[60], ByteView ssid, const uint8_t *bssid,
                            const uint8_t *pmkid) noexcept {
    pectin_wifi_pack_sae_result(command, ssid, bssid, pmkid);
}

inline void pack_ccmp_key(uint8_t (&out)[kWsecKeyBytes], const uint8_t *bssid, unsigned index,
                          const uint8_t *key, const uint8_t *rsc) noexcept {
    pectin_wifi_pack_ccmp_key(out, bssid, index, key, rsc);
}

inline bool flow_stopped(uint8_t flow, AccessCategory category) noexcept {
    return pectin_wifi_flow_stopped(flow, static_cast<uint8_t>(category));
}

inline void pack_station_data(uint8_t *frame, uint16_t size, uint8_t sequence, AccessCategory category) noexcept {
    pectin_wifi_pack_station_data(frame, size, sequence, static_cast<uint8_t>(category));
}

} // namespace pectin::wifi
