#include "cyw43455_link.hpp"
#include "apple_wcl.hpp"

namespace pectin::wifi::native {

namespace {
struct BeaconCapture {
    uint8_t *buffer;
    size_t *length;
};

void capture_selected_beacon(void *context, const ScanBss &bss) noexcept {
    auto *cap = static_cast<BeaconCapture *>(context);
    if (!cap || !cap->buffer || !cap->length) return;
    *cap->length = pectin_wifi_write_wcl_beacon(&bss, cap->buffer, kWclBeaconBytesMax);
}
} // namespace

bool begin_wcl_native_join(ControlLink &radio, ByteView wire, const uint8_t *pmk, unsigned pmk_len,
                           bool pmk_passphrase, StationBss &selected,
                           uint8_t *beacon_out, size_t *beacon_len) noexcept {
    WclJoinRequest request{};
    if (pectin_wifi_read_wcl_join_request(wire, &request) != JoinRequestResult::Valid || !request.candidate_count) return false;
    const bool open = request.authentication == PersonalAuthentication::Open;
    const bool sae = request.authentication == PersonalAuthentication::Wpa3Sae;
    const auto rsn = open ? ByteView{} : find_ie(request.association_ies, 48);
    const auto rank = [](void *context, const ScanBss &bss) noexcept {
        const auto &join = *static_cast<const WclJoinRequest *>(context);
        return pectin_wifi_wcl_candidate_rank(join.candidates, join.candidate_count, bss.bssid, bss.chanspec);
    };
    if (beacon_len) *beacon_len = 0;
    BeaconCapture cap{beacon_out, beacon_len};
    uint16_t candidate_channels[10]{};
    const auto candidate_channel_count = pectin_wifi_candidate_channels(request.candidates, &candidate_channels);
    StationBss station{};
    if (!radio.join_native(request.ssid, rsn, kAnyBssid, station, sae, open, pmk, pmk_len,
                           pmk_passphrase, rank, &request,
                           beacon_out ? capture_selected_beacon : nullptr, &cap,
                           candidate_channel_count ? candidate_channels : nullptr,
                           candidate_channel_count)) return false;
    mem_copy(&selected, &station, sizeof(selected));
    return true;
}

} // namespace pectin::wifi::native
