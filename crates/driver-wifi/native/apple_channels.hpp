#pragma once

#include <stddef.h>

namespace pectin::wifi::native {

// wifi_native_channels.hpp declares the firmware inventory. The worker zeroes
// the entire object before its first read and publishes it under the station lock.
static_assert(sizeof(FirmwareScanChannel) == 6 && alignof(FirmwareScanChannel) == 2);
static_assert(offsetof(FirmwareScanChannel, chanspec) == 0 && offsetof(FirmwareScanChannel, flags) == 2);
static_assert(offsetof(FirmwareScanChannel, widths) == 4);
static_assert(kFirmwareScanChannelMax == 177);
static_assert(sizeof(FirmwareScanChannels) == 1072 && alignof(FirmwareScanChannels) == 4);
static_assert(offsetof(FirmwareScanChannels, count) == 0 && offsetof(FirmwareScanChannels, country) == 4);
static_assert(offsetof(FirmwareScanChannels, entries) == 8);
static_assert(kSupportedChannelBytes == 0x12d8 && kChannelIncludeFlagsOffset == 0x12c8);

extern "C" {
unsigned pectin_wifi_wcl_primary_channel(uint16_t) noexcept;
uint16_t pectin_wifi_primary_scan_chanspec(uint32_t, uint32_t) noexcept;
uint16_t pectin_wifi_wide_channel_flag(uint32_t) noexcept;
bool pectin_wifi_parse_firmware_scan_channels(ByteView, FirmwareScanChannels *) noexcept;
uint16_t pectin_wifi_firmware_scan_flags(uint16_t, uint32_t) noexcept;
bool pectin_wifi_read_firmware_country(ByteView, char *) noexcept;
bool pectin_wifi_channel_country_matches(const char *, const uint8_t *) noexcept;
unsigned pectin_wifi_write_supported_channels(const FirmwareScanChannels *, uint32_t, uint32_t, uint8_t *) noexcept;
}

inline unsigned wcl_primary_channel(uint16_t chanspec) noexcept {
    return pectin_wifi_wcl_primary_channel(chanspec);
}

inline uint16_t primary_scan_chanspec(uint32_t number, uint32_t flags) noexcept {
    return pectin_wifi_primary_scan_chanspec(number, flags);
}

inline uint16_t wide_channel_flag(uint32_t chanspec) noexcept {
    return pectin_wifi_wide_channel_flag(chanspec);
}

inline bool parse_firmware_scan_channels(ByteView wire, FirmwareScanChannels &channels) noexcept {
    return pectin_wifi_parse_firmware_scan_channels(wire, &channels);
}

inline uint16_t firmware_scan_flags(uint16_t flags, uint32_t info) noexcept {
    return pectin_wifi_firmware_scan_flags(flags, info);
}

inline bool read_firmware_country(ByteView country, char (&code)[4]) noexcept {
    return pectin_wifi_read_firmware_country(country, code);
}

inline bool channel_country_matches(const FirmwareScanChannels &channels, const uint8_t *data) noexcept {
    return !data[kChannelCountryRequestedOffset] ||
        pectin_wifi_channel_country_matches(channels.country, data + kChannelCountryOffset);
}

inline unsigned write_supported_channels(const FirmwareScanChannels &channels, uint8_t *data) noexcept {
    // Only the filter words are inputs. The remainder can be uninitialized.
    return pectin_wifi_write_supported_channels(&channels, load_le32(data + kChannelIncludeFlagsOffset),
                                                load_le32(data + kChannelExcludeFlagsOffset), data);
}

} // namespace pectin::wifi::native
