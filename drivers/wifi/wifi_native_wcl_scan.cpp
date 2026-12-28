#include "wifi_native_wcl_scan.hpp"
#include "cyw43455_station.hpp"

#if defined(PECTIN_RUST_WIFI)
#include "apple_wcl.hpp"

namespace pectin::wifi::native {

bool WclScanRequest::channel_at(unsigned index, WclChannel &out) const noexcept {
    return index < channel_count && pectin_wifi_wcl_channel(channels, index, &out);
}

bool WclScanRequest::ssid_at(unsigned index, ByteView &out) const noexcept {
    return index < ssid_count && pectin_wifi_wcl_ssid(ssids, index, &out);
}

bool read_wcl_scan_request(ByteView wire, WclScanRequest &out) noexcept {
    return pectin_wifi_read_wcl_scan_request(wire, &out);
}

bool build_scan_target(const WclScanRequest &request, const FirmwareScanChannels &allowed, EscanTarget &target,
                       uint16_t (&channels)[kFirmwareScanChannelMax], ByteView (&ssids)[kEscanMaxSsids]) noexcept {
    return pectin_wifi_build_scan_target(&request, &allowed, &target, channels, ssids);
}

size_t write_wcl_beacon(const ScanBss &bss, uint8_t *destination, size_t capacity) noexcept {
    return pectin_wifi_write_wcl_beacon(&bss, destination, capacity);
}

uint32_t wcl_scan_status(uint32_t firmware_status) noexcept {
    return pectin_wifi_wcl_scan_status(firmware_status);
}

} // namespace pectin::wifi::native
#else
namespace pectin::wifi::native {
namespace {

constexpr unsigned kNameLength = 0x1c, kNameBytes = 0x20;
constexpr unsigned kChannelCount = 0x54, kChannelFirst = 0x58, kChannelStride = 12;
constexpr unsigned kSsidCount = 0x1318, kSsidFirst = 0x131c, kSsidStride = 56;
constexpr unsigned kSsidMax = 10;

void copy_bytes(uint8_t *out, const uint8_t *in, size_t count) noexcept {
    for (size_t index = 0; index < count; ++index) out[index] = in[index];
}

} // namespace

bool WclScanRequest::channel_at(unsigned index, WclChannel &out) const noexcept {
    if (!channels.bytes || index >= channel_count || index >= channels.count / kChannelStride) return false;
    const auto *channel = channels.bytes + index * kChannelStride;
    out = {load_le32(channel), load_le32(channel + 4), load_le32(channel + 8)};
    return true;
}

bool WclScanRequest::ssid_at(unsigned index, ByteView &out) const noexcept {
    if (!ssids.bytes || index >= ssid_count || index >= ssids.count / kSsidStride) return false;
    const auto *entry = ssids.bytes + index * kSsidStride;
    const unsigned length = load_le32(entry + 4);
    if (length > 32) return false;
    out = {entry + 8, length};
    return true;
}

bool read_wcl_scan_request(ByteView wire, WclScanRequest &out) noexcept {
    if (!wire.bytes || wire.count != kWclScanRequestBytes) return false;
    const unsigned channels = load_le32(wire.bytes + kChannelCount);
    const unsigned ssids = load_le32(wire.bytes + kSsidCount);
    const unsigned name = load_le32(wire.bytes + kNameLength);
    if (channels > (kSsidCount - kChannelFirst) / kChannelStride || ssids > kSsidMax || name > 32) return false;
    WclScanRequest request{wire.bytes[4] != 0, load_le32(wire.bytes + 0x40), {}, channels, ssids,
                           {wire.bytes + kNameBytes, name},
                           {wire.bytes + kChannelFirst, channels * kChannelStride},
                           {wire.bytes + kSsidFirst, ssids * kSsidStride}};
    copy_bytes(request.bssid, wire.bytes + 0x14, sizeof(request.bssid));
    for (unsigned index = 0; index < ssids; ++index) {
        ByteView ssid{};
        if (!request.ssid_at(index, ssid)) return false;
    }
    out = request;
    return true;
}

bool build_scan_target(const WclScanRequest &request, const FirmwareScanChannels &allowed, EscanTarget &target,
                       uint16_t (&channels)[kFirmwareScanChannelMax], ByteView (&ssids)[kEscanMaxSsids]) noexcept {
    if (request.channel_count > kEscanMaxChannels || request.ssid_count > kEscanMaxSsids) return false;
    // A hidden network answers only when asked by name. macOS puts one name in the request when the user picks a
    // network, and a list when it reconnects by itself. As in Apple's driver, the list replaces the single name.
    // Every other scan listens, so it reveals no names. The firmware decides where it may transmit.
    const bool active = request.scan_type == 1 && (request.name.count || request.ssid_count);
    const bool single = active && !request.ssid_count;
    target = {active, channels, 0, ssids, single ? 1 : request.ssid_count};
    for (unsigned index = 0; index < allowed.count; ++index) {
        const auto channel = allowed.entries[index];
        bool selected = !request.channel_count;
        for (unsigned item = 0; item < request.channel_count && !selected; ++item) {
            WclChannel requested{};
            selected = request.channel_at(item, requested) &&
                primary_scan_chanspec(requested.number, requested.flags) == channel.chanspec;
        }
        if (selected) channels[target.channel_count++] = channel.chanspec;
    }
    if (!target.channel_count) return false;
    if (single) ssids[0] = request.name;
    for (unsigned index = 0; index < request.ssid_count; ++index)
        if (!request.ssid_at(index, ssids[index])) return false;
    return true;
}

size_t write_wcl_beacon(const ScanBss &bss, uint8_t *destination, size_t capacity) noexcept {
    const auto ies = bss.information_elements;
    const unsigned channel = wcl_primary_channel(bss.chanspec);
    if (!destination || capacity < kWclBeaconHeaderBytes || !channel ||
        (bss.control_channel && bss.control_channel != channel) || !unicast_bssid(bss.bssid) ||
        bss.ssid.count > 32 || (bss.ssid.count && !bss.ssid.bytes) || bss.rssi >= 0 || bss.rssi < -127 ||
        ies.count > kWclBeaconIeMax || ies.count > capacity - kWclBeaconHeaderBytes ||
        (ies.count && (!ies.bytes || !valid_ies(ies)))) return 0;

    for (size_t index = 0; index < kWclBeaconHeaderBytes; ++index) destination[index] = 0;
    store_le32(destination, static_cast<uint32_t>(ies.count));
    store_le16(destination + 0x04, bss.chanspec);
    copy_bytes(destination + 0x06, bss.ssid.bytes, bss.ssid.count);
    destination[0x26] = static_cast<uint8_t>(bss.ssid.count);
    destination[0x27] = static_cast<uint8_t>(channel);
    copy_bytes(destination + 0x29, bss.bssid, sizeof(bss.bssid));
    store_le32(destination + 0x30, static_cast<uint32_t>(bss.rssi));
    store_le16(destination + 0x34, static_cast<uint16_t>(bss.phy_noise));
    store_le16(destination + 0x36, static_cast<uint16_t>(bss.snr));
    store_le16(destination + 0x38, bss.beacon_interval);
    store_le16(destination + 0x3a, bss.capability);
    // The version-109 record carries SSID, PHY noise and SNR. macOS ignores the RSSI unless it is marked valid.
    const bool rssi_valid = !(bss.firmware_flags & 0x10u);
    const unsigned flags = 0x3002u | ((bss.firmware_flags & 4u) << 4) | (rssi_valid ? 0x4000u : 0u);
    store_le32(destination + 0x40, flags);
    copy_bytes(destination + kWclBeaconHeaderBytes, ies.bytes, ies.count);
    return kWclBeaconHeaderBytes + ies.count;
}

uint32_t wcl_scan_status(uint32_t firmware_status) noexcept {
    if (!firmware_status) return 0;
    return firmware_status <= 255 ? 0xe0820400u | firmware_status : 0xe3ff8100u;
}

} // namespace pectin::wifi::native
#endif
