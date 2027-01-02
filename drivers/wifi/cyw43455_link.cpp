#include "cyw43455_link.hpp"
#include "cyw43455_station.hpp"
#if PECTIN_WIFI_NATIVE_RUNTIME
#include "apple_wcl.hpp"
#endif

namespace pectin::wifi {
ControlLink::~ControlLink() {
    pectin_wifi_link_close(&transport);
}

extern "C" bool pectin_wifi_link_exchange(LinkWorker, uint32_t, bool, const char *, uint8_t *,
                                          uint32_t, bool, ByteView, uint32_t *) noexcept;

bool ControlLink::exchange(uint32_t command, bool set, const char *name, uint8_t *data,
                           uint32_t bytes, bool allow_short, ByteView selector, uint32_t *read_bytes) noexcept {
    return pectin_wifi_link_exchange(worker(), command, set, name, data, bytes, allow_short, selector, read_bytes);
}

namespace {
struct PersonalScan {
    ByteView ssid;
    const uint8_t *bssid;
    StationBss &selected;
    bool sae;
    bool open;
    ControlLink::JoinTarget *target;
    uint32_t selected_rank = UINT32_MAX;
    bool found = false;
};

void copy_personal_bss(const ScanBss &bss, ByteView rsn, StationBss &selected) noexcept {
#if defined(PECTIN_RUST_WIFI)
    pectin_wifi_copy_personal_bss(&bss, rsn, &selected);
#else
    mem_copy(selected.bssid, bss.bssid, 6);
    selected.chanspec = bss.chanspec;
    selected.rssi = bss.rssi;
    uint8_t ch = bss.control_channel;
    if (!ch) {
        const unsigned center = bss.chanspec & 0xffu;
        const unsigned width = (bss.chanspec >> 11) & 7u;
        const unsigned sideband = (bss.chanspec >> 8) & 7u;
        if (width >= 2 && width <= 5) {
            const unsigned sub = 1u << (width - 2);
            if (sideband < sub) {
                const int p = static_cast<int>(center + 4u * sideband) - static_cast<int>(2u * (sub - 1u));
                if (p > 0 && p <= 196) ch = static_cast<uint8_t>(p);
            }
        }
    }
    selected.channel = ch;
    const auto rsnxe = find_ie(bss.information_elements, 244);
    selected.rsnxe_bytes = rsnxe.count <= kRsnxeMax ? static_cast<uint8_t>(rsnxe.count) : 0;
    if (selected.rsnxe_bytes) mem_copy(selected.rsnxe, rsnxe.bytes, rsnxe.count);
    selected.sae_h2e = rsnxe.count >= 3 && (rsnxe.bytes[2] & (1u << 5));
    selected.rsn_bytes = static_cast<uint16_t>(rsn.count);
    if (rsn.count) mem_copy(selected.rsn, rsn.bytes, rsn.count);
#endif
}

void select_personal_bss(void *context, const ScanBss &bss) noexcept {
    auto &selection = *static_cast<PersonalScan *>(context);
    auto &selected = selection.selected;
#if PECTIN_WIFI_NATIVE_RUNTIME
    if (selection.target) {
        const auto rank = native::pectin_wifi_select_wcl_join(selection.target, &bss, selection.selected_rank, &selected);
        if (rank != UINT32_MAX) {
            selection.selected_rank = rank;
            selection.found = true;
        }
        return;
    }
#endif
    uint32_t rank = 0;
    ScanBss named = bss;
#if !defined(PECTIN_WIFI_NATIVE_RUNTIME)
    auto *target = selection.target;
    if (target && target->rank && hidden_ssid(bss.ssid)) named.ssid = selection.ssid;
#endif
    if (!matches_personal_network(named, selection.ssid, selection.bssid)) return;
#if !defined(PECTIN_WIFI_NATIVE_RUNTIME)
    if (target && target->rank) rank = target->rank(nullptr, bss);
#endif
#if defined(PECTIN_RUST_WIFI)
    if (!pectin_wifi_select_personal_bss(&bss, rank, selection.found, selection.selected_rank,
                                         selection.open, selection.sae, &selected)) return;
#else
    if (rank == UINT32_MAX || (selection.found &&
        (rank > selection.selected_rank || (rank == selection.selected_rank && bss.rssi <= selected.rssi)))) return;
    const auto rsn = find_ie(bss.information_elements, 48);
    if (!selection.open && !rsn_personal(rsn, selection.sae)) return;
    copy_personal_bss(bss, selection.open ? ByteView{} : rsn, selected);
#endif
#if !defined(PECTIN_WIFI_NATIVE_RUNTIME)
    if (target && target->report) target->report(target->context, named);
#endif
    selection.selected_rank = rank;
    selection.found = true;
}
} // namespace

bool ControlLink::station_iovar(const char *name, uint32_t value) noexcept {
    uint8_t payload[4];
    store_le32(payload, value);
    return iovar(kSetIovar, name, payload, sizeof(payload));
}

bool ControlLink::enable_sae_events() noexcept {
    uint8_t legacy[16]{};
    if (!iovar(kGetIovar, "event_msgs", legacy, sizeof(legacy))) return false;
    uint8_t mask[4 + kExtendedEventBytes];
    pack_sae_events(mask, legacy);
    if (!iovar(kSetIovar, "event_msgs_ext", mask, sizeof(mask))) return false;
    const uint8_t query[]{1, 0, 0, kExtendedEventBytes};
    uint32_t bytes = 0;
    uint8_t active[sizeof(mask)]{};
    const bool read = exchange(kGetIovar, false, "event_msgs_ext", active, sizeof(active), true,
                               {query, sizeof(query)}, &bytes);
    const bool valid = read && bytes > 4 + kExtAuthTxStatus / 8 && active[0] == 1 &&
                       active[2] > kExtAuthTxStatus / 8;
    klog("[pectin:wifi] SAE event mask accepted (readback=%u bytes=%u bits187-189=%u)\n",
         valid, bytes, valid ? (active[4 + kExtAuthRequest / 8] >> 3) & 7u : 0u);
    return true;
}

void ControlLink::log_sae_configuration() noexcept {
    uint8_t cap[769];
    mem_zero(cap, sizeof(cap));
    const bool read = iovar(kGetIovar, "cap", cap, sizeof(cap) - 1, true);
    bool external_sae = false;
    for (unsigned i = 0; read && cap[i];) {
        if (cap[i] == ' ') { ++i; continue; }
        const unsigned start = i;
        while (cap[i] && cap[i] != ' ') ++i;
        if ((i - start == 6 && same_bytes(cap + start, reinterpret_cast<const uint8_t *>("extsae"), 6)) ||
            (i - start == 7 && same_bytes(cap + start, reinterpret_cast<const uint8_t *>("sae_ext"), 7))) {
            external_sae = true;
            break;
        }
    }
    const char *const fields[]{"auth", "wpa_auth", "mfp"};
    uint32_t values[3]{};
    unsigned read_fields = 0;
    for (unsigned i = 0; i < 3; ++i) {
        uint8_t value[4]{};
        if (!iovar(kGetIovar, fields[i], value, sizeof(value))) continue;
        values[i] = load_le32(value);
        read_fields |= 1u << i;
    }
    klog("[pectin:wifi] SAE configuration (cap_read=%u external=%u read_mask=%u auth=%u wpa_auth=%x mfp=%u)\n",
         read, external_sae, read_fields, values[0], values[1], values[2]);
}

bool ControlLink::set_pmk(const uint8_t *pmk, unsigned len, bool passphrase) noexcept {
    constexpr uint32_t kWlcSetWsecPmk = 268;
    constexpr unsigned kMaxPmkBytes = 64;
    if (!pmk || !len || len > kMaxPmkBytes) return false;
    uint8_t payload[4 + kMaxPmkBytes]{};
    store_le16(payload + 0, static_cast<uint16_t>(len));
    store_le16(payload + 2, passphrase ? 1u : 0u);
    mem_copy(payload + 4, pmk, len);
    const bool ok = exchange(kWlcSetWsecPmk, true, nullptr, payload, sizeof(payload), false);
    erase_secret(payload, sizeof(payload));
    klog("[pectin:wifi] WLC_SET_WSEC_PMK len=%u pass=%u ok=%u\n", len, passphrase, ok);
    return ok;
}

bool ControlLink::join_personal(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid,
                                StationBss &bss, bool sae) noexcept {
    return join_native(ssid, rsn, wanted_bssid, bss, sae, false, nullptr, 0, false);
}

bool ControlLink::join_native(ByteView ssid, ByteView rsn, const uint8_t *wanted_bssid,
                              StationBss &bss, bool sae, bool open, const uint8_t *pmk, unsigned pmk_len,
                              bool /*pmk_passphrase*/, JoinTarget *target) noexcept {
    last_join_fail_step_ = 0;
    if (!ssid.count || ssid.count > 32 || !ssid.bytes) { last_join_fail_step_ = 1; return false; }
    constexpr uint8_t kDefaultWpa2Rsn[]{
        48, 20, 1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 2, 0, 0
    };
    if (!open && !sae && !rsn.count) rsn = {kDefaultWpa2Rsn, sizeof(kDefaultWpa2Rsn)};
    if (!open && (!rsn_personal(rsn, sae) || rsn.count > kRsnIeMax)) { last_join_fail_step_ = 2; return false; }
    if (state.phase != Station::Idle) (void)disconnect();
    state.sae = !open && sae;
    state.association.open = open;
    state.association.fw_supplicant = !open && !sae && pmk && pmk_len > 0;
    state.association.sae_started = false;
    state.sae_logs = 0;
    state.association.reason = 0;
    state.association.deauth = true;
    PersonalScan scan_state{ssid, wanted_bssid, bss, state.sae, state.association.open, target};
    if (target && target->channel_count > 0) {
        const EscanTarget targeted{false, target->channels, target->channel_count, nullptr, 0};
        for (unsigned attempt = 0; attempt < 2 && !scan_state.found; ++attempt)
            (void)pectin_wifi_link_scan(worker(), {}, select_personal_bss, &scan_state, nullptr, &targeted);
    }
    // A full scan takes seconds. macOS can ask again if this one misses the network too.
    if (!scan_state.found)
        (void)pectin_wifi_link_scan(worker(), {}, select_personal_bss, &scan_state, nullptr, nullptr);
    if (!scan_state.found || !station_join_chanspec(bss)) {
        last_join_fail_step_ = scan_state.found ? 4 : 3;
        klog("[pectin:wifi] no matching BSS for %s (requested=%012llx)\n",
             state.association.open ? "Open" : (state.sae ? "WPA3-SAE" : "WPA2-PSK"),
             static_cast<unsigned long long>(mac_number(wanted_bssid)));
        return false;
    }
    if (state.sae && (!bss.channel || !enable_sae_events())) { last_join_fail_step_ = 9; return false; }
    // Note: Raspberry Pi CYW43455 firmware 7.45.265 does not include the in-firmware supplicant
    // ("sup_wpa" / "wsec_pmk" are absent). Keep EAPOL on host so Wpa2Supplicant runs M1-M4 & G1-G2.
    assoc_rsn_len_ = 0;
    if (state.association.open) {
        if (!station_iovar("auth", 0) || !station_iovar("wsec", 0) ||
            !station_iovar("mfp", 0) || !station_iovar("wpa_auth", 0)) {
            last_join_fail_step_ = 5;
            return false;
        }
    } else {
        uint8_t association_ie[kRsnIeMax];
        mem_copy(association_ie, rsn.bytes, rsn.count);
        mem_copy(assoc_rsn_, rsn.bytes, rsn.count);
        assoc_rsn_len_ = rsn.count;
        if (!iovar(kSetIovar, "wpaie", association_ie, static_cast<uint32_t>(rsn.count))) {
            last_join_fail_step_ = 6;
            return false;
        }
        if (!station_iovar("auth", state.sae ? 3 : 0) || !station_iovar("wsec", 4) ||
            !station_iovar("mfp", state.sae ? 2 : 0) || !station_iovar("wpa_auth", state.sae ? 0x40000 : 0x80)) {
            last_join_fail_step_ = 7;
            return false;
        }
    }
    if (state.sae) log_sae_configuration();
    uint8_t request[70];
    pack_station_join(request, ssid, bss);
    state.association.ssid_bytes = static_cast<unsigned>(ssid.count);
    mem_copy(state.association.ssid, ssid.bytes, ssid.count);
    mem_copy(state.association.bssid, bss.bssid, sizeof(state.association.bssid));
    ++state.association.generation;
    state.phase = Station::Joining;
    if (iovar(kSetIovar, "join", request, sizeof(request))) {
        last_join_fail_step_ = 0;
        klog("[pectin:wifi] %s association submitted (bssid=%012llx channel=%u scan_chanspec=%04x "
             "join_chanspec=%04x rssi=%d fw_sup=%u)\n",
             state.association.open ? "Open" : (state.sae ? "WPA3" : "WPA2"),
             static_cast<unsigned long long>(mac_number(bss.bssid)),
             bss.channel, bss.chanspec, station_join_chanspec(bss), bss.rssi, state.association.fw_supplicant);
        return true;
    }
    last_join_fail_step_ = 8;
    state.phase = Station::Failed;
    return false;
}

unsigned ControlLink::association_rsn(uint8_t *out, uint8_t *rsnxe, unsigned &rsnxe_bytes) noexcept {
    constexpr unsigned kAssocInfoMax = 512;
    uint8_t ies[kAssocInfoMax];
    mem_zero(ies, sizeof(ies));
    uint32_t returned = 0;
    if (!exchange(kGetIovar, false, "assoc_info", ies, sizeof(ies), true, {}, &returned) || returned < 8)
        return 0;
    const unsigned req = load_le32(ies);
    const unsigned resp = load_le32(ies + 4);
    if (!req || req > sizeof(ies)) return 0;
    mem_zero(ies, sizeof(ies));
    if (!exchange(kGetIovar, false, "assoc_req_ies", ies, sizeof(ies), true, {}, &returned) ||
        returned < req) return 0;
    const auto rsn = find_ie({ies, req}, 48);
    if (!rsn_personal(rsn, state.sae)) return 0;
    mem_copy(out, rsn.bytes, rsn.count);
    const auto extension = find_ie({ies, req}, 244);
    rsnxe_bytes = extension.count <= kRsnxeMax ? static_cast<unsigned>(extension.count) : 0;
    if (rsnxe_bytes) mem_copy(rsnxe, extension.bytes, rsnxe_bytes);
    klog("[pectin:wifi] firmware association RSNE read (request=%u response=%u rsn=%zu)\n", req, resp, rsn.count);
    return static_cast<unsigned>(rsn.count);
}

bool ControlLink::set_ccmp_key(bool pairwise, unsigned index, const uint8_t *key, const uint8_t *rsc) noexcept {
    if ((pairwise && index != 0) || (!pairwise && index > (state.sae ? 5u : 3u))) return false;
    uint8_t data[kWsecKeyBytes];
    pack_ccmp_key(data, pairwise ? state.association.bssid : nullptr, index, key, rsc);
    const bool written = iovar(kSetIovar, "wsec_key", data, sizeof(data));
    erase_secret(data, sizeof(data));
    if (written) {
        if (pairwise) pairwise_key_ = key != nullptr;
        else if (key) group_keys_ |= 1u << index;
        else group_keys_ &= ~(1u << index);
    }
    return written;
}

bool ControlLink::authorize() noexcept {
    if ((state.phase != Station::Joining && state.phase != Station::Associated && state.phase != Station::Connected) ||
        !pairwise_key_ || !(group_keys_ & 0x0fu) || (state.sae && !(group_keys_ & 0x30u)))
        return false;
    state.phase = Station::Connected;
    return true;
}

bool ControlLink::confirm_wpa2_roam(StationBss &bss, uint8_t *request_rsn, unsigned &request_bytes) noexcept {
    if (state.phase != Station::Roaming || state.sae) return false;
    uint8_t peer[6]{};
    if (!pectin_wifi_link_read_bssid(worker(), peer) || !same_bytes(peer, state.association.roam_peer, 6)) {
        klog("[pectin:wifi] WPA2 roam BSSID readback mismatch\n");
        return false;
    }

    constexpr uint32_t get_bss_info = 136; // WLC_GET_BSS_INFO
    uint8_t response[kControlPayloadMax];
    uint8_t query[4];
    store_le32(query, sizeof(response));
    uint32_t returned = 0;
    ScanBss current{};
    if (!exchange(get_bss_info, false, nullptr, response, sizeof(response), true,
                  {query, sizeof(query)}, &returned) || returned < sizeof(query) ||
        !parse_bss_info({response + sizeof(query), returned - sizeof(query)}, current) ||
        !validate_wpa2_roam(current, {state.association.ssid, state.association.ssid_bytes}, state.association.roam_peer, peer)) {
        klog("[pectin:wifi] WPA2 roam BSS information unverified (bytes=%u)\n", returned);
        return false;
    }

    uint8_t request_rsnxe[kRsnxeMax];
    unsigned request_rsnxe_bytes = 0;
    request_bytes = association_rsn(request_rsn, request_rsnxe, request_rsnxe_bytes);
    if (!request_bytes || state.phase != Station::Roaming || !clear_keys() ||
        !pectin_wifi_link_read_bssid(worker(), peer) || !same_bytes(peer, state.association.roam_peer, 6) ||
        state.phase != Station::Roaming) {
        klog("[pectin:wifi] WPA2 roam security handoff failed (request_rsn=%u)\n", request_bytes);
        return false;
    }
    copy_personal_bss(current, find_ie(current.information_elements, 48), bss);
    mem_copy(state.association.bssid, peer, sizeof(state.association.bssid));
    state.phase = Station::Associated;
    klog("[pectin:wifi] WPA2 roam verified (bssid=%012llx channel=%u chanspec=%04x generation=%u)\n",
         static_cast<unsigned long long>(mac_number(peer)), bss.channel, bss.chanspec, state.association.generation);
    return true;
}

bool ControlLink::clear_keys() noexcept {
    bool cleared = !pairwise_key_ || set_ccmp_key(true, 0, nullptr, nullptr);
    for (unsigned i = 0; i < 6; ++i)
        if ((group_keys_ & (1u << i)) && !set_ccmp_key(false, i, nullptr, nullptr)) cleared = false;
    return cleared;
}

bool ControlLink::disconnect() noexcept {
    constexpr uint32_t disassoc = 52;
    const bool started = state.phase != Station::Idle;
    if (state.association.sae_started) finish_sae(nullptr);
    state.phase = Station::Idle;
    const bool down = !started || exchange(disassoc, true, nullptr, nullptr, 0, false);
    const bool keys_cleared = clear_keys();
    return down && keys_cleared;
}

bool ControlLink::send_sae(ByteView frame, const StationBss &bss) noexcept {
    if (!state.association.sae_started || state.phase != Station::Joining || frame.count < 6 || frame.count > kSaeFrameMax ||
        load_le16(frame.bytes) != 3) return false;
    uint8_t payload[32 + kSaeFrameMax];
    pack_sae_tx(payload, frame, bss, ++state.association.mgmt_id);
    const bool accepted = iovar(kSetIovar, "mgmt_frame", payload, static_cast<uint32_t>(32 + frame.count));
    klog("[pectin:wifi] SAE TX (transaction=%u status=%u submitted=%u)\n",
         load_le16(frame.bytes + 2), load_le16(frame.bytes + 4), accepted);
    return accepted;
}

bool ControlLink::finish_sae(const uint8_t *pmkid) noexcept {
    if (!state.association.sae_started) return false;
    state.association.sae_started = false;
    uint8_t payload[60];
    pack_sae_result(payload, {state.association.ssid, state.association.ssid_bytes}, state.association.bssid, pmkid);
    const bool accepted = iovar(kSetIovar, "auth_status", payload, sizeof(payload));
    klog("[pectin:wifi] SAE auth_status (success=%u accepted=%u)\n", pmkid != nullptr, accepted);
    return accepted;
}

} // namespace pectin::wifi
