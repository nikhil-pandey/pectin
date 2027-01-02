#include "sdio_bcm2712_dat1.hpp"
#include "wifi_native_registry.hpp"

#include "aes_accel.hpp"
#include "apple_wcl.hpp"
#include "worker.hpp"

inline void *operator new(size_t, void *memory) noexcept { return memory; }

namespace pectin::wifi::native {
namespace {

struct NativeStation {
    sdio::Bcm2712Host host;
    sdio::Dat1Interrupt irq{host};
    ControlLink radio{host};
    MmioRegion firmware;
    FirmwareDescriptor descriptor{};
    WorkerSession session;
};

[[gnu::cold, clang::minsize]] void dispose(NativeStation *station) noexcept {
    pectin_wifi_wpa2_reset(&station->session.wpa2);
    erase_secret(&station->session.pending_eapol, sizeof(station->session.pending_eapol));
    erase_secret(station->session.last_join_request, sizeof(station->session.last_join_request));
    erase_secret(station->session.endpoint.cached_pmk, sizeof(station->session.endpoint.cached_pmk));
    erase_secret(station->session.endpoint.key_ring, sizeof(station->session.endpoint.key_ring));
    if (station->session.endpoint.lock) kpi_IOLockFree(station->session.endpoint.lock);
    station->~NativeStation();
    kpi_IOFreeData(station, sizeof(NativeStation));
}

bool is_broadcast_or_zero(const uint8_t *mac) noexcept {
    constexpr uint8_t ff[6]{0xff, 0xff, 0xff, 0xff, 0xff, 0xff};
    return same_bytes(mac, ff, 6) || same_bytes(mac, kAnyBssid, 6);
}

void service_cipher_keys(NativeStation &station) noexcept {
    auto &endpoint = station.session.endpoint;
    for (;;) {
        PendingCipherKey item{};
        bool have = false;
        kpi_IOLockLock(endpoint.lock);
        if (endpoint.key_head != endpoint.key_tail) {
            mem_copy(&item, &endpoint.key_ring[endpoint.key_head], sizeof(item));
            erase_secret(&endpoint.key_ring[endpoint.key_head], sizeof(PendingCipherKey));
            endpoint.key_head = (endpoint.key_head + 1u) % StationEndpoint::kKeyRingSize;
            have = true;
        }
        kpi_IOLockUnlock(endpoint.lock);
        if (!have) break;

        if (item.cipher_type == 6u || item.cipher_type == 9u) {
            kpi_IOLockLock(endpoint.lock);
            erase_secret(endpoint.cached_pmk, sizeof(endpoint.cached_pmk));
            if (item.key_len && item.key_len <= sizeof(endpoint.cached_pmk)) {
                mem_copy(endpoint.cached_pmk, item.key_data, item.key_len);
                endpoint.cached_pmk_len = item.key_len;
                endpoint.cached_pmk_passphrase = (item.cipher_type == 9u);
            } else {
                endpoint.cached_pmk_len = 0;
                endpoint.cached_pmk_passphrase = false;
            }
            kpi_IOLockUnlock(endpoint.lock);
            klog("[pectin:wifi] native PMK cached len=%u pass=%u\n", item.key_len, item.cipher_type == 9u);
        } else if (item.cipher_type == 0u) {
            (void)pectin_wifi_link_clear_keys(station.radio.worker());
            klog("[pectin:wifi] native cipher keys cleared\n");
        } else if (item.cipher_type == 5u || item.cipher_type == 8u) {
            const bool pairwise = !is_broadcast_or_zero(item.key_ea) && item.key_index == 0u;
            const bool ok = pectin_wifi_link_set_ccmp_key(station.radio.worker(), pairwise, item.key_index,
                                                       item.key_len ? item.key_data : nullptr, nullptr);
            klog("[pectin:wifi] native key applied cipher=%u pairwise=%u idx=%u ok=%u\n",
                 item.cipher_type, pairwise, item.key_index, ok);
            if (ok && pectin_wifi_link_authorize(&station.radio.state)) {
                kpi_IOLockLock(endpoint.lock);
                endpoint.connected = true;
                kpi_IOLockUnlock(endpoint.lock);
                klog("[pectin:wifi] native host RSN authorized -> Connected\n");
            }
        } else {
            klog("[pectin:wifi] native cipher=%u ignored\n", item.cipher_type);
        }
        erase_secret(&item, sizeof(item));
    }
}

void service_roam(NativeStation &station, ControlLink::Station &prev_state) noexcept {
    if (!station.session.roam_pending) return;
    station.session.roam_pending = false;
    auto &endpoint = station.session.endpoint;
    uint8_t pmk[32];
    uint8_t active_mac[6];
    uint8_t old_bssid[6];
    bool have_pmk = false;
    kpi_IOLockLock(endpoint.lock);
    if (endpoint.cached_pmk_len == sizeof(pmk)) {
        mem_copy(pmk, endpoint.cached_pmk, sizeof(pmk));
        have_pmk = true;
    }
    mem_copy(active_mac, endpoint.radio_address, sizeof(active_mac));
    mem_copy(old_bssid, endpoint.active_bss.bssid, sizeof(old_bssid));
    kpi_IOLockUnlock(endpoint.lock);

    StationBss new_bss{};
    uint8_t rsn[kRsnIeMax];
    unsigned rsn_len = 0;
    if (have_pmk && pectin_wifi_link_confirm_roam(station.radio.worker(), &new_bss, rsn, &rsn_len)) {
        erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
        pectin_wifi_wpa2_reset(&station.session.wpa2);
        const bool armed = pectin_wifi_wpa2_arm(&station.session.wpa2, pmk, new_bss.bssid, active_mac, {rsn, rsn_len}, now_usec());
        erase_secret(pmk, sizeof(pmk));
        if (armed) {
            kpi_IOLockLock(endpoint.lock);
            mem_copy(&endpoint.active_bss, &new_bss, sizeof(new_bss));
            endpoint.connected = false;
            kpi_IOLockUnlock(endpoint.lock);
            prev_state = ControlLink::Station::Associated;
            klog("[pectin:wifi] native WPA2 roam re-armed for bssid=%012llx\n",
                 static_cast<unsigned long long>(pectin_wifi_mac_number(new_bss.bssid)));
            return;
        }
    }
    erase_secret(pmk, sizeof(pmk));
    pectin_wifi_wpa2_reset(&station.session.wpa2);
    erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
    (void)pectin_wifi_link_disconnect(station.radio.worker());
    kpi_IOLockLock(endpoint.lock);
    endpoint.associated = false;
    endpoint.connected = false;
    endpoint.connect_complete_sent = false;
    endpoint.active_beacon_len = 0;
    endpoint.active_rsn_len = 0;
    kpi_IOLockUnlock(endpoint.lock);
    pectin_wifi_notify(&endpoint.wcl, WclNotice::Deauthenticated, old_bssid, 1);
    prev_state = ControlLink::Station::Idle;
}

void service_leave_and_abort(NativeStation &station, ControlLink::Station &prev_state) noexcept {
    auto &endpoint = station.session.endpoint;
    kpi_IOLockLock(endpoint.lock);
    const bool leave = endpoint.leave_pending;
    const bool abort = endpoint.join_abort_pending;
    endpoint.leave_pending = false;
    endpoint.join_abort_pending = false;
    uint8_t bssid[6];
    mem_copy(bssid, endpoint.active_bss.bssid, 6);
    kpi_IOLockUnlock(endpoint.lock);
    if (!leave && !abort) return;

    const bool was_joining = (prev_state == ControlLink::Station::Joining);
    const bool was_up = (prev_state == ControlLink::Station::Associated ||
                         prev_state == ControlLink::Station::Connected);
    pectin_wifi_wpa2_reset(&station.session.wpa2);
    erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
    erase_secret(station.session.last_join_request, sizeof(station.session.last_join_request));
    station.session.have_last_join = false;
    station.session.join_retry_pending = false;
    station.session.join_retries = 0;
    (void)pectin_wifi_link_disconnect(station.radio.worker());
    kpi_IOLockLock(endpoint.lock);
    endpoint.associated = false;
    endpoint.connected = false;
    endpoint.connect_complete_sent = false;
    endpoint.cached_rssi = 0;
    endpoint.cached_rate_mbps = 0;
    endpoint.cached_nrate = 0;
    endpoint.active_beacon_len = 0;
    endpoint.active_rsn_len = 0;
    mem_zero(&endpoint.active_bss, sizeof(endpoint.active_bss));
    kpi_IOLockUnlock(endpoint.lock);
    prev_state = ControlLink::Station::Idle;
    if (abort && was_joining) pectin_wifi_notify(&endpoint.wcl, WclNotice::AssociationFailed, bssid, 1);
    else if (leave && was_up) pectin_wifi_notify(&endpoint.wcl, WclNotice::LinkDown, bssid, 0);
    klog("[pectin:wifi] native station disconnected (leave=%u abort=%u)\n", leave, abort);
}

void service_join(NativeStation &station, ControlLink::Station &prev_state) noexcept {
    auto &endpoint = station.session.endpoint;
    uint8_t request[kWclAssociateBytes];
    uint8_t pmk[64];
    unsigned pmk_len = 0;
    uint8_t old_bssid[6];
    bool was_up = false;
    bool pending = false;
    bool is_retry = false;
    kpi_IOLockLock(endpoint.lock);
    const auto source = pectin_wifi_join_source(endpoint.join_pending, endpoint.associated, endpoint.connected,
                                               station.session.join_retry_pending, station.session.have_last_join, endpoint.radio_up);
    pending = source != JoinSource::None;
    if (pending) {
        is_retry = source == JoinSource::Retry;
        mem_copy(request, is_retry ? station.session.last_join_request : endpoint.join_request, sizeof(request));
        pmk_len = endpoint.cached_pmk_len;
        if (pmk_len) mem_copy(pmk, endpoint.cached_pmk, pmk_len);
        if (!is_retry) {
            was_up = source == JoinSource::Replace;
            mem_copy(old_bssid, endpoint.active_bss.bssid, sizeof(old_bssid));
            endpoint.join_pending = false;
        }
    }
    kpi_IOLockUnlock(endpoint.lock);
    if (!pending) return;

    station.session.join_retry_pending = false;
    if (!is_retry) {
        mem_copy(station.session.last_join_request, request, sizeof(request));
        station.session.have_last_join = true;
        station.session.join_retries = 0;
    }
    station.session.roam_pending = false;
    pectin_wifi_wpa2_reset(&station.session.wpa2);
    erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
    if (was_up) {
        kpi_IOLockLock(endpoint.lock);
        endpoint.associated = false;
        endpoint.connected = false;
        endpoint.connect_complete_sent = false;
        endpoint.active_beacon_len = 0;
        endpoint.active_rsn_len = 0;
        kpi_IOLockUnlock(endpoint.lock);
        pectin_wifi_notify(&endpoint.wcl, WclNotice::LinkDown, old_bssid, 0);
    }
    StationBss selected{};
    WclJoinPlan plan;
    const bool submitted = pectin_wifi_prepare_wcl_join({request, sizeof(request)}, &plan) &&
        pectin_wifi_link_join(station.radio.worker(), plan.ssid, plan.rsn, kAnyBssid, &selected,
                              plan.sae, plan.open, pmk_len != 0, &plan);
    if (submitted && station.radio.fw_supplicant() && pmk_len == 32u) {
        uint8_t active_mac[6];
        kpi_IOLockLock(endpoint.lock);
        mem_copy(active_mac, endpoint.radio_address, sizeof(active_mac));
        kpi_IOLockUnlock(endpoint.lock);
        (void)pectin_wifi_wpa2_arm(&station.session.wpa2, pmk, selected.bssid, active_mac, {}, now_usec());
    }
    erase_secret(pmk, sizeof(pmk));
    if (!submitted) {
        klog("[pectin:wifi] native WCL join submit failed\n");
        erase_secret(station.session.last_join_request, sizeof(station.session.last_join_request));
        station.session.have_last_join = false;
        station.session.join_retries = 0;
        pectin_wifi_notify(&endpoint.wcl, WclNotice::AssociationFailed, plan.first_bssid, 1);
        prev_state = ControlLink::Station::Idle;
        return;
    }

    const auto assoc_rsn = station.radio.last_assoc_rsn();
    int16_t live_noise = 0;
    const bool got_noise = pectin_wifi_link_read_noise(station.radio.worker(), &live_noise);
    kpi_IOLockLock(endpoint.lock);
    if (got_noise) endpoint.cached_noise = live_noise;
    const int16_t noise = endpoint.cached_noise;
    mem_copy(&endpoint.active_bss, &selected, sizeof(selected));
    if (plan.beacon_len && plan.beacon_len <= sizeof(endpoint.active_beacon)) {
        mem_copy(endpoint.active_beacon, plan.beacon, plan.beacon_len);
        if (load_le16(endpoint.active_beacon + 0x34) == 0 && noise < 0 && noise >= -127) {
            store_le16(endpoint.active_beacon + 0x34, static_cast<uint16_t>(noise));
            if (selected.rssi < 0 && selected.rssi >= -127)
                store_le16(endpoint.active_beacon + 0x36,
                           static_cast<uint16_t>(selected.rssi > noise ? selected.rssi - noise : 0));
        }
        endpoint.active_beacon_len = plan.beacon_len;
    } else {
        endpoint.active_beacon_len = 0;
    }
    if (assoc_rsn.bytes && assoc_rsn.count && assoc_rsn.count <= sizeof(endpoint.active_rsn)) {
        mem_copy(endpoint.active_rsn, assoc_rsn.bytes, assoc_rsn.count);
        endpoint.active_rsn_len = assoc_rsn.count;
    } else {
        endpoint.active_rsn_len = 0;
    }
    endpoint.associated = false;
    endpoint.connected = false;
    endpoint.connect_complete_sent = false;
    endpoint.cached_rssi = selected.rssi;
    endpoint.cached_rate_mbps = (selected.chanspec & 0xc000u) == 0xc000u ? 433u : 72u;
    endpoint.cached_nrate = 0;
    kpi_IOLockUnlock(endpoint.lock);
    prev_state = ControlLink::Station::Joining;
}

void service_station_state(NativeStation &station, ControlLink::Station &prev_state) noexcept {
    auto &endpoint = station.session.endpoint;
    const auto cur = station.radio.station();
    if (cur == prev_state) return;

    uint8_t bssid[6];
    mem_copy(bssid, station.radio.bssid(), 6);
    if (cur == ControlLink::Station::Associated) {
        if (station.session.wpa2.armed) pectin_wifi_confirm_assoc(station.radio.worker(), &station.session);
        int16_t noise = 0;
        const bool got_noise = pectin_wifi_link_read_noise(station.radio.worker(), &noise);
        const bool host_rsn = !station.radio.fw_supplicant();
        kpi_IOLockLock(endpoint.lock);
        if (got_noise) endpoint.cached_noise = noise;
        endpoint.associated = true;
        if (host_rsn) endpoint.connect_complete_sent = true;
        kpi_IOLockUnlock(endpoint.lock);
        klog("[pectin:wifi] native WCL posting assoc complete (bssid=%012llx host_rsn=%u)\n",
             static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)), host_rsn);
        pectin_wifi_notify(&endpoint.wcl, host_rsn ? WclNotice::AssociatedAndConnected : WclNotice::Associated, bssid, 0);
    } else if (cur == ControlLink::Station::Connected) {
        erase_secret(station.session.last_join_request, sizeof(station.session.last_join_request));
        station.session.have_last_join = false;
        station.session.join_retry_pending = false;
        station.session.join_retries = 0;
        int16_t rssi = 0, noise = 0;
        uint32_t rate = 0;
        const bool got_rssi = pectin_wifi_link_read_rssi(station.radio.worker(), &rssi);
        const bool got_noise = pectin_wifi_link_read_noise(station.radio.worker(), &noise);
        const bool got_rate = pectin_wifi_link_read_rate(station.radio.worker(), &rate);
        // The router's channel can be wider than the one both sides agreed on.
        uint16_t chanspec = 0;
        uint32_t nrate = 0;
        const bool got_nrate = pectin_wifi_link_read_nrate(station.radio.worker(), &nrate);
        const bool got_channel = pectin_wifi_link_read_chanspec(station.radio.worker(), &chanspec) && wcl_primary_channel(chanspec);
        klog("[pectin:wifi] connected on channel %u (chanspec=%04x router=%04x rate=%u nrate=%08x country=%s)\n",
             wcl_primary_channel(chanspec), chanspec, endpoint.active_bss.chanspec, rate, nrate,
             endpoint.channels.country);
        kpi_IOLockLock(endpoint.lock);
        if (got_channel) endpoint.active_bss.chanspec = chanspec;
        const bool need_assoc = !endpoint.associated;
        const bool need_connect = !endpoint.connect_complete_sent;
        endpoint.associated = true;
        endpoint.connected = true;
        endpoint.connect_complete_sent = true;
        if (got_rssi) endpoint.cached_rssi = rssi;
        if (got_noise) endpoint.cached_noise = noise;
        if (got_rate) endpoint.cached_rate_mbps = rate;
        if (got_nrate) endpoint.cached_nrate = nrate;
        char country[3]{};
        if (endpoint.active_beacon_len > kWclBeaconHeaderBytes &&
            pectin_wifi_router_country({endpoint.active_beacon + kWclBeaconHeaderBytes,
                                        endpoint.active_beacon_len - kWclBeaconHeaderBytes}, country) &&
            (country[0] != endpoint.channels.country[0] || country[1] != endpoint.channels.country[1])) {
            mem_copy(endpoint.pending_country, country, sizeof(country));
            endpoint.country_pending = true;
        }
        kpi_IOLockUnlock(endpoint.lock);
        if (need_assoc) {
            klog("[pectin:wifi] native WCL posting assoc+connect complete (bssid=%012llx)\n",
                 static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)));
            const auto notice = need_connect ? WclNotice::AssociatedAndConnected : WclNotice::Associated;
            pectin_wifi_notify(&endpoint.wcl, notice, bssid, 0);
        } else if (need_connect) {
            klog("[pectin:wifi] native WCL posting connect complete (bssid=%012llx)\n",
                 static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)));
            pectin_wifi_notify(&endpoint.wcl, WclNotice::Connected, bssid, 0);
        }
    } else if (cur == ControlLink::Station::Failed) {
        const uint16_t reason = station.radio.last_disconnect_reason() ? station.radio.last_disconnect_reason() : 1u;
        const bool is_deauth = station.radio.last_disconnect_deauth();
        kpi_IOLockLock(endpoint.lock);
        const auto failure = pectin_wifi_join_failure({
            endpoint.connect_complete_sent, endpoint.associated, station.session.have_last_join, station.session.join_retries,
            endpoint.radio_up, endpoint.leave_pending, endpoint.join_abort_pending, endpoint.join_pending,
        });
        const bool can_retry = failure == JoinFailure::Retry;
        endpoint.associated = false;
        endpoint.connected = false;
        endpoint.connect_complete_sent = false;
        endpoint.cached_rssi = 0;
        endpoint.cached_rate_mbps = 0;
        endpoint.cached_nrate = 0;
        endpoint.active_beacon_len = 0;
        endpoint.active_rsn_len = 0;
        kpi_IOLockUnlock(endpoint.lock);
        if (can_retry) {
            ++station.session.join_retries;
            klog("[pectin:wifi] native WCL association failed (reason=%u), retrying (%u/2)\n",
                 reason, station.session.join_retries);
            pectin_wifi_wpa2_reset(&station.session.wpa2);
            erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
            (void)pectin_wifi_link_disconnect(station.radio.worker());
            kpi_IOSleep(100);
            station.session.join_retry_pending = true;
            prev_state = ControlLink::Station::Idle;
            return;
        }
        erase_secret(station.session.last_join_request, sizeof(station.session.last_join_request));
        station.session.have_last_join = false;
        station.session.join_retries = 0;
        if (failure == JoinFailure::Handshake) {
            klog("[pectin:wifi] native WCL handshake failed reason=%u bssid=%012llx\n",
                 reason, static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)));
            pectin_wifi_notify(&endpoint.wcl, WclNotice::HandshakeFailed, bssid, reason);
        } else if (failure == JoinFailure::Association) {
            klog("[pectin:wifi] native WCL join failed reason=%u bssid=%012llx\n",
                 reason, static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)));
            pectin_wifi_notify(&endpoint.wcl, WclNotice::AssociationFailed, bssid, reason);
        } else {
            klog("[pectin:wifi] native WCL link lost reason=%u deauth=%u bssid=%012llx\n",
                 reason, is_deauth, static_cast<unsigned long long>(pectin_wifi_mac_number(bssid)));
            const auto notice = is_deauth ? WclNotice::Deauthenticated : WclNotice::Disassociated;
            pectin_wifi_notify(&endpoint.wcl, notice, bssid, reason);
        }
        pectin_wifi_wpa2_reset(&station.session.wpa2);
        (void)pectin_wifi_link_disconnect(station.radio.worker());
        prev_state = ControlLink::Station::Idle;
        return;
    }
    prev_state = cur;
}

bool start_firmware(NativeStation &station) noexcept {
    auto &endpoint = station.session.endpoint;
    station.session.tx_service = {endpoint.lock, &endpoint.tx, &endpoint.tx_rings,
                                  &station.session.activity.tx, &endpoint.tx_packets};
    station.session.decrypt = pectin::aes::aes128_decrypt_block;
    return pectin_wifi_start_firmware(station.radio.worker(), &station.firmware.mapping(), &station.descriptor,
                                      &station.session);
}

// The firmware halted or the bus stopped answering. Tells macOS that the connection is gone, starts the
// firmware again with the settings macOS chose, and reports the driver as available, so that macOS can rejoin.
bool restart_firmware(NativeStation &station, bool irq_ok, ControlLink::Station &prev_state) noexcept {
    auto &endpoint = station.session.endpoint;
    klog("[pectin:wifi] native firmware transport stopped, restarting\n");
    pectin_wifi_stop_requests(&endpoint);
    kpi_IOLockLock(endpoint.lock);
    const bool joining = prev_state == ControlLink::Station::Joining ||
                         (endpoint.associated && !endpoint.connect_complete_sent);
    const bool was_up = endpoint.connect_complete_sent;
    uint8_t bssid[6], address[6];
    mem_copy(bssid, endpoint.active_bss.bssid, sizeof(bssid));
    mem_copy(address, endpoint.radio_address, sizeof(address));
    char country[3];
    mem_copy(country, endpoint.channels.country, sizeof(country));
    endpoint.join_pending = false;
    endpoint.leave_pending = false;
    endpoint.join_abort_pending = false;
    endpoint.associated = false;
    endpoint.connected = false;
    endpoint.connect_complete_sent = false;
    endpoint.cached_rssi = 0;
    endpoint.cached_rate_mbps = 0;
    endpoint.cached_nrate = 0;
    endpoint.active_beacon_len = 0;
    endpoint.active_rsn_len = 0;
    mem_zero(&endpoint.active_bss, sizeof(endpoint.active_bss));
    erase_secret(endpoint.key_ring, sizeof(endpoint.key_ring));
    endpoint.key_head = endpoint.key_tail = 0;
    kpi_IOLockUnlock(endpoint.lock);
    pectin_wifi_wpa2_reset(&station.session.wpa2);
    erase_secret(&station.session.pending_eapol, sizeof(station.session.pending_eapol));
    erase_secret(station.session.last_join_request, sizeof(station.session.last_join_request));
    station.session.have_last_join = false;
    station.session.join_retry_pending = false;
    station.session.join_retries = 0;
    station.session.roam_pending = false;
    prev_state = ControlLink::Station::Idle;
    if (was_up) pectin_wifi_notify(&endpoint.wcl, WclNotice::Deauthenticated, bssid, 1);
    else if (joining) pectin_wifi_notify(&endpoint.wcl, WclNotice::AssociationFailed, bssid, 1);
    (void)publish_mac80211_availability(false);

    station.irq.pause();
    station.radio.~ControlLink();
    new (&station.radio) ControlLink(station.host);
    if (!station.host.restart() || !start_firmware(station) || (irq_ok && !station.irq.resume())) return false;

    kpi_IOLockLock(endpoint.lock);
    if (!endpoint.mac_pending && !same_bytes(address, endpoint.radio_address, sizeof(address))) {
        mem_copy(endpoint.pending_address, address, sizeof(address));
        endpoint.mac_pending = true;
    }
    if (!endpoint.country_pending && !same_bytes(reinterpret_cast<const uint8_t *>(country),
                                                reinterpret_cast<const uint8_t *>(endpoint.channels.country), 2)) {
        mem_copy(endpoint.pending_country, country, sizeof(country));
        endpoint.country_pending = true;
    }
    // The firmware starts with the radio on.
    endpoint.power_target = endpoint.radio_up;
    endpoint.power_pending = !endpoint.radio_up;
    endpoint.accepting = true;
    kpi_IOLockUnlock(endpoint.lock);
    (void)publish_mac80211_availability(true);
    klog("[pectin:wifi] native firmware restarted\n");
    return true;
}

void wake_native_station(void *context) noexcept {
    if (context) static_cast<sdio::Dat1Interrupt *>(context)->wake();
}

void worker(void *context) noexcept {
    auto *station = static_cast<NativeStation *>(context);
    if (!start_mac80211_service(station->session.endpoint)) {
        dispose(station);
        kpi_IOExitThread();
        return;
    }
    const bool irq_ok = station->irq.start();
    if (irq_ok) {
        station->session.endpoint.wake_context = &station->irq;
        station->session.endpoint.wake_worker = wake_native_station;
    }
    auto prev_state = ControlLink::Station::Idle;
    for (;;) {
        station->host.begin_firmware_probe();
        service_leave_and_abort(*station, prev_state);
        // airportd may have missed the first availability event before attachment.
        if (pectin_wifi_service_power(station->radio.worker(), &station->session.endpoint))
            (void)publish_mac80211_availability(true);
        pectin_wifi_service_address(station->radio.worker(), &station->session.endpoint);
        service_cipher_keys(*station);
        service_join(*station, prev_state);
        const uint64_t rx_before = station->session.activity.rx;
        const uint64_t tx_before = station->session.activity.tx;
        if (!pectin_wifi_link_service(station->radio.worker())) {
            if (restart_firmware(*station, irq_ok, prev_state)) continue;
            kpi_IOLockLock(station->session.endpoint.lock);
            station->session.endpoint.radio_up = false;
            kpi_IOLockUnlock(station->session.endpoint.lock);
            klog("[pectin:wifi] native firmware restart failed, Wi-Fi stays off\n");
            break;
        }
        pectin_wifi_flush_reply(station->radio.worker(), &station->session);
        service_roam(*station, prev_state);
        service_station_state(*station, prev_state);
        const auto tx_state = pectin_wifi_skywalk_service(station->radio.worker());
        const bool rx_more = station->radio.has_rx_pending();
        if (irq_ok && (station->session.activity.rx != rx_before || station->session.activity.tx != tx_before))
            station->irq.note_progress();
        const auto cur_st = station->radio.station();
        if (cur_st != ControlLink::Station::Joining && cur_st != ControlLink::Station::Associated &&
            !station->session.pending_eapol.active) {
            pectin_wifi_service_country(station->radio.worker(), &station->session.endpoint);
            pectin_wifi_service_scan(station->radio.worker(), &station->session.endpoint,
                                     irq_ok ? station->irq.view() : sdio::Dat1View{});
        }

        pectin_wifi_finish_pass(station->radio.worker(), &station->session.endpoint, &station->session.activity,
                                irq_ok ? station->irq.view() : sdio::Dat1View{},
                                tx_state, rx_more, station->session.join_retry_pending);
    }
    kpi_IOExitThread();
}

} // namespace

extern "C" bool pectin_wifi_start_station(bool is_d0, const IoMapping *firmware,
                                          const FirmwareDescriptor *descriptor) noexcept {
    void *memory = kpi_IOMallocData(sizeof(NativeStation));
    if (!memory) return false;
    auto *station = new (memory) NativeStation;
    mem_zero(&station->session.endpoint, sizeof(station->session.endpoint));
    station->session.endpoint.lock = kpi_IOLockAlloc();
    station->firmware.mapping() = *firmware;
    station->descriptor = *descriptor;
    if (station->session.endpoint.lock && station->host.initialize(is_d0) && start_firmware(*station)) {
        int16_t noise = 0;
        if (pectin_wifi_link_read_noise(station->radio.worker(), &noise)) station->session.endpoint.cached_noise = noise;
        station->session.endpoint.radio_up = true;
        if (kpi_IOCreateThread(worker, station)) return true;
    }
    dispose(station);
    return false;
}

} // namespace pectin::wifi::native
