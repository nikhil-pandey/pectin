#pragma once

#include "cyw43455_scan.hpp"

namespace pectin::wifi {

inline constexpr unsigned kStationFrameMax = 1514;
inline constexpr unsigned kStationFrameHead = kSdpcmHeader + 4;
inline constexpr unsigned kRsnIeMax = 257, kRsnxeMax = 17;
inline constexpr uint32_t kSetSsidEvent = 0;
inline constexpr uint32_t kDeauthEvent = 5;
inline constexpr uint32_t kDeauthIndEvent = 6;
inline constexpr uint32_t kDisassocIndEvent = 12;
inline constexpr uint32_t kLinkEvent = 16;
inline constexpr uint32_t kRoamEvent = 19;
inline constexpr uint32_t kPskSupEvent = 46;
inline constexpr uint32_t kSupKeyedStatus = 6;
inline constexpr uint32_t kExtAuthRequest = 187;
inline constexpr uint32_t kExtAuthFrame = 188;
inline constexpr uint32_t kExtAuthTxStatus = 189;
inline constexpr unsigned kSaeFrameMax = 512;

inline void erase_secret(void *bytes, size_t count) noexcept {
    auto *p = static_cast<volatile uint8_t *>(bytes);
    while (count--) *p++ = 0;
}

constexpr bool same_bytes(const uint8_t *a, const uint8_t *b, size_t count) noexcept {
    for (size_t i = 0; i < count; ++i) if (a[i] != b[i]) return false;
    return true;
}

inline constexpr uint8_t kAnyBssid[6]{};

constexpr uint8_t kExtendedEventBytes = (197 + 7) / 8;

struct StationBss {
    uint8_t bssid[6]{};
    uint16_t chanspec = 0;
    int16_t rssi = -128;
    uint16_t rsn_bytes = 0;
    uint8_t channel = 0;
    bool sae_h2e = false;
    uint8_t rsnxe_bytes = 0;
    uint8_t rsnxe[kRsnxeMax];
    uint8_t rsn[kRsnIeMax]{};
};

inline constexpr unsigned kWsecKeyBytes = 164;

// Wi-Fi Multimedia access categories, in the order of macOS's queues.
enum class AccessCategory : uint8_t { BestEffort, Background, Video, Voice };
inline constexpr unsigned kAccessCategories = 4;
inline constexpr AccessCategory kTransmitOrder[kAccessCategories]{
    AccessCategory::Voice, AccessCategory::Video, AccessCategory::BestEffort, AccessCategory::Background};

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

// Each station worker retains the input buffers through these calls.
extern "C" {
bool pectin_wifi_unicast_bssid(const uint8_t *) noexcept;
uint64_t pectin_wifi_mac_number(const uint8_t *) noexcept;
bool pectin_wifi_eapol_frame(ByteView) noexcept;
bool pectin_wifi_router_country(ByteView, char *) noexcept;
bool pectin_wifi_dhcp_frame(ByteView) noexcept;
}

} // namespace pectin::wifi
