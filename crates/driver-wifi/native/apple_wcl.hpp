#pragma once

#include "apple_channels.hpp"

struct IO80211CommandGate;

namespace pectin::wifi {
class ControlLink;
struct StationBss;
}

namespace pectin::wifi::native {

inline constexpr uint32_t kWclAssociate = 442;
inline constexpr size_t kWclAssociateBytes = 0x6fc;

enum class PersonalAuthentication { Open, Wpa2Psk, Wpa3Sae };
enum class JoinRequestResult { Valid, Invalid, UnsupportedAuthentication };

struct WclJoinCandidate {
    uint8_t bssid[6];
    uint16_t chanspec;
};

struct WclJoinRequest {
    PersonalAuthentication authentication;
    ByteView ssid;
    unsigned candidate_count;
    // The SSID, candidate records and association IEs borrow the request buffer.
    ByteView candidates;
    ByteView association_ies;
};

// Runs on the radio worker. Success means the firmware accepted the join
// command. Association and authorization arrive separately.
bool begin_wcl_native_join(ControlLink &radio, ByteView wire, const uint8_t *pmk, unsigned pmk_len,
                           bool pmk_passphrase, StationBss &selected,
                           uint8_t *beacon_out = nullptr, size_t *beacon_len = nullptr) noexcept;

inline constexpr uint32_t kWclScanRequest = 441;
inline constexpr size_t kWclScanRequestBytes = 0x1550;
inline constexpr size_t kWclBeaconHeaderBytes = 0x44;
inline constexpr size_t kWclBeaconIeMax = 2048;
inline constexpr size_t kWclBeaconBytesMax = kWclBeaconHeaderBytes + kWclBeaconIeMax;

struct WclScanRequest {
    bool private_address;
    uint32_t scan_type;
    uint8_t bssid[6];
    unsigned channel_count;
    unsigned ssid_count;
    // The name of the one network to look for, such as a hidden network to join. Empty in other scans.
    ByteView name;
    // The name, channel and SSID records borrow the request buffer.
    ByteView channels;
    ByteView ssids;
};

static_assert(kWclScanRequestBytes == 0x1550 && kWclAssociateBytes == 0x6fc);
static_assert(kWclBeaconHeaderBytes == 0x44 && kWclBeaconIeMax == 2048);
static_assert(kEscanMaxSsids == 10 && kEscanMaxChannels == 400);
struct IO80211Controller;
struct IO80211SkywalkInterface;
struct LinkQuality;

struct WclKernelTarget {
    IO80211Controller *controller;
    IO80211SkywalkInterface *station;
    IO80211CommandGate *gate;
};

enum class WclNotice : uint32_t {
    CountryChanged = 0, AssociationFailed = 1, Associated = 2, AssociatedAndConnected = 3,
    Connected = 4, HandshakeFailed = 5, Deauthenticated = 6, Disassociated = 7, LinkDown = 8,
};

static_assert(sizeof(WclKernelTarget) == 24 && alignof(WclKernelTarget) == 8);
static_assert(offsetof(WclKernelTarget, controller) == 0 && offsetof(WclKernelTarget, station) == 8);
static_assert(offsetof(WclKernelTarget, gate) == 16);
static_assert(sizeof(WclNotice) == 4 && alignof(WclNotice) == 4);
static_assert(sizeof(WclScanRequest) == 72 && alignof(WclScanRequest) == 8);
static_assert(offsetof(WclScanRequest, private_address) == 0 && offsetof(WclScanRequest, scan_type) == 4);
static_assert(offsetof(WclScanRequest, bssid) == 8 && offsetof(WclScanRequest, channel_count) == 16);
static_assert(offsetof(WclScanRequest, ssid_count) == 20 && offsetof(WclScanRequest, name) == 24);
static_assert(offsetof(WclScanRequest, channels) == 40 && offsetof(WclScanRequest, ssids) == 56);
static_assert(sizeof(WclJoinCandidate) == 8 && alignof(WclJoinCandidate) == 2);
static_assert(offsetof(WclJoinCandidate, bssid) == 0 && offsetof(WclJoinCandidate, chanspec) == 6);
static_assert(sizeof(WclJoinRequest) == 64 && alignof(WclJoinRequest) == 8);
static_assert(offsetof(WclJoinRequest, authentication) == 0 && offsetof(WclJoinRequest, ssid) == 8);
static_assert(offsetof(WclJoinRequest, candidate_count) == 24 && offsetof(WclJoinRequest, candidates) == 32);
static_assert(offsetof(WclJoinRequest, association_ies) == 48);
static_assert(sizeof(PersonalAuthentication) == 4 && alignof(PersonalAuthentication) == 4);
static_assert(static_cast<unsigned>(PersonalAuthentication::Open) == 0 &&
              static_cast<unsigned>(PersonalAuthentication::Wpa2Psk) == 1 &&
              static_cast<unsigned>(PersonalAuthentication::Wpa3Sae) == 2);
static_assert(sizeof(JoinRequestResult) == 4 && alignof(JoinRequestResult) == 4);
static_assert(static_cast<unsigned>(JoinRequestResult::Valid) == 0 &&
              static_cast<unsigned>(JoinRequestResult::Invalid) == 1 &&
              static_cast<unsigned>(JoinRequestResult::UnsupportedAuthentication) == 2);

// Request views point into the original WCL message. The radio worker keeps it
// alive through target selection, scan delivery and join candidate ranking.
extern "C" {
bool pectin_wifi_read_wcl_scan_request(ByteView, WclScanRequest *) noexcept;
bool pectin_wifi_build_scan_target(const WclScanRequest *, const FirmwareScanChannels *, EscanTarget *,
                                   uint16_t *, ByteView *) noexcept;
bool pectin_wifi_matches_scan(const uint8_t *, ByteView, const EscanTarget *, const ScanBss *) noexcept;
size_t pectin_wifi_write_wcl_beacon(const ScanBss *, uint8_t *, size_t) noexcept;
uint32_t pectin_wifi_wcl_scan_status(uint32_t) noexcept;
void pectin_wifi_post_scan(const WclKernelTarget *, bool *, const ScanBss *, uint32_t, uint8_t *) noexcept;
void pectin_wifi_notify(const WclKernelTarget *, WclNotice, const uint8_t *, uint16_t) noexcept;
void pectin_wifi_post_quality(const WclKernelTarget *, const LinkQuality *) noexcept;
bool pectin_wifi_wcl_candidate(ByteView, unsigned, WclJoinCandidate *) noexcept;
unsigned pectin_wifi_candidate_channels(ByteView, uint16_t (*)[10]) noexcept;
uint32_t pectin_wifi_wcl_candidate_rank(ByteView, unsigned, const uint8_t *, uint16_t) noexcept;
JoinRequestResult pectin_wifi_read_wcl_join_request(ByteView, WclJoinRequest *) noexcept;
}

} // namespace pectin::wifi::native
