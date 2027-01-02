#pragma once

#include "cyw43455_control.hpp"

namespace pectin::wifi::native {

inline constexpr int kIoctlSupportedChannels = 27;
inline constexpr size_t kSupportedChannelBytes = 0x12d8;
inline constexpr size_t kChannelIncludeFlagsOffset = 0x12c8;
inline constexpr unsigned kSupportedChannelMax = (kChannelIncludeFlagsOffset - 8) / 12;
inline constexpr size_t kChannelExcludeFlagsOffset = 0x12cc;
inline constexpr size_t kChannelCountryRequestedOffset = 0x12d1;
inline constexpr size_t kChannelCountryOffset = 0x12d2;
inline constexpr unsigned kFirmwareScanChannelMax = 14 + (196 - 34 + 1);

struct FirmwareScanChannel {
    uint16_t chanspec;
    uint16_t flags;
    uint16_t widths; // Wider channel flags from the firmware inventory in apple.rs.
};

struct FirmwareScanChannels {
    unsigned count;
    char country[4];
    FirmwareScanChannel entries[kFirmwareScanChannelMax];
};

static_assert(kFirmwareScanChannelMax <= kSupportedChannelMax);
static_assert(kChannelCountryOffset + 3 <= kSupportedChannelBytes);

// The worker initializes the inventory before publication under the station lock.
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
bool pectin_wifi_channel_country_matches(const char *, const uint8_t *) noexcept;
unsigned pectin_wifi_write_supported_channels(const FirmwareScanChannels *, uint32_t, uint32_t, uint8_t *) noexcept;
}

inline unsigned wcl_primary_channel(uint16_t chanspec) noexcept {
    return pectin_wifi_wcl_primary_channel(chanspec);
}

inline bool channel_country_matches(const FirmwareScanChannels &channels, const uint8_t *data) noexcept {
    const auto *requested = data[kChannelCountryRequestedOffset] ? data + kChannelCountryOffset : nullptr;
    return pectin_wifi_channel_country_matches(channels.country, requested);
}

inline unsigned write_supported_channels(const FirmwareScanChannels &channels, uint8_t *data) noexcept {
    // Only the filter words are inputs. The remainder can be uninitialized.
    return pectin_wifi_write_supported_channels(&channels, load_le32(data + kChannelIncludeFlagsOffset),
                                                load_le32(data + kChannelExcludeFlagsOffset), data);
}

} // namespace pectin::wifi::native
