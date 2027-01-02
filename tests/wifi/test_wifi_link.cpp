// The real ControlLink keeps references to its backplane and SDIO host.
// Let C++ construct and destroy them together. Rust owns the scripted radio.
#include "cyw43455_link.hpp"

namespace pectin::sdio {

Bcm2712Host::~Bcm2712Host() = default;

} // namespace pectin::sdio

namespace pectin::wifi {

struct Session {
    sdio::Bcm2712Host host;
    Backplane bus{host};
    ControlLink link{bus};
    StationBss selected;
};

struct Handles {
    Session *owner;
    ControlLink *link;
    StationBss *selected;
    LinkWorker worker;
};

static_assert(sizeof(Handles) == 40 && alignof(Handles) == 8);
static_assert(offsetof(Handles, owner) == 0 && offsetof(Handles, link) == 8 &&
              offsetof(Handles, selected) == 16);
static_assert(offsetof(Handles, worker) == 24);
using Target = ControlLink::JoinTarget;
static_assert(sizeof(Target) == 40 && alignof(Target) == 8);
static_assert(offsetof(Target, channels) == 0 && offsetof(Target, channel_count) == 8 &&
              offsetof(Target, rank) == 16 && offsetof(Target, report) == 24 && offsetof(Target, context) == 32);
static_assert(sizeof(ByteView) == 16 && alignof(ByteView) == 8 &&
              offsetof(ByteView, bytes) == 0 && offsetof(ByteView, count) == 8);
static_assert(sizeof(ScanBss) == 56 && alignof(ScanBss) == 8 &&
              offsetof(ScanBss, bssid) == 0 && offsetof(ScanBss, ssid) == 24);
static_assert(sizeof(StationBss) == 290 && alignof(StationBss) == 2 && offsetof(StationBss, bssid) == 0);
static_assert(unsigned(ControlLink::Station::Connected) == 3 && unsigned(ControlLink::Tx::Sent) == 0 &&
              unsigned(ControlLink::Tx::Blocked) == 1 && unsigned(ControlLink::TxRing::Idle) == 0 &&
              unsigned(ControlLink::TxRing::Retry) == 2);
static_assert(unsigned(AccessCategory::BestEffort) == 0 && unsigned(AccessCategory::Background) == 1 &&
              unsigned(AccessCategory::Video) == 2 && unsigned(AccessCategory::Voice) == 3);
static_assert(kSdpcmHeader == 12 && kBcdcHeader == 16 && kSdpcmControlChannel == 0 &&
              kSdpcmEventChannel == 1 && kSdpcmDataChannel == 2 && kSetIovar == 263);
static_assert(kEscanV2Bytes == 80 && kEscanEvent == 69 && kSetSsidEvent == 0 &&
              kEventPartial == 8 && kEventSuccess == 0);

extern "C" Handles pectin_link_open() noexcept {
    auto *session = new Session;
    return {session, &session->link, &session->selected, session->link.worker()};
}
extern "C" void pectin_link_close(Session *session) noexcept { delete session; }

#ifndef PECTIN_RUST_WIFI
// The reference profile binds the original constexpr functions directly.
static_assert(sizeof(BdcFrame) == 24 && alignof(BdcFrame) == 8);
static_assert(offsetof(BdcFrame, ethernet) == 0 && offsetof(BdcFrame, interface) == 16 && offsetof(BdcFrame, priority) == 17);
static_assert(sizeof(EscanTarget) == 40 && alignof(EscanTarget) == 8);
static_assert(offsetof(EscanTarget, active) == 0 && offsetof(EscanTarget, channels) == 8);
static_assert(offsetof(EscanTarget, channel_count) == 16 && offsetof(EscanTarget, ssids) == 24);
static_assert(offsetof(EscanTarget, ssid_count) == 32);
extern "C" decltype(&targeted_escan) const pectin_link_escan = targeted_escan;
static_assert(static_cast<unsigned>(SaeRequest::Invalid) == 0 && static_cast<unsigned>(SaeRequest::Start) == 1 &&
              static_cast<unsigned>(SaeRequest::Abort) == 2);
static_assert(sizeof(FirmwareEvent) == 40 && alignof(FirmwareEvent) == 8);
static_assert(offsetof(FirmwareEvent, type) == 0 && offsetof(FirmwareEvent, status) == 4);
static_assert(offsetof(FirmwareEvent, reason) == 8 && offsetof(FirmwareEvent, flags) == 12);
static_assert(offsetof(FirmwareEvent, interface) == 14 && offsetof(FirmwareEvent, bsscfg) == 15);
static_assert(offsetof(FirmwareEvent, peer) == 16 && offsetof(FirmwareEvent, payload) == 24);
static_assert(offsetof(ScanBss, bssid) == 0 && offsetof(ScanBss, chanspec) == 6);
static_assert(offsetof(ScanBss, control_channel) == 8 && offsetof(ScanBss, rssi) == 10);
static_assert(offsetof(ScanBss, phy_noise) == 12 && offsetof(ScanBss, snr) == 14);
static_assert(offsetof(ScanBss, firmware_flags) == 16 && offsetof(ScanBss, beacon_interval) == 18);
static_assert(offsetof(ScanBss, capability) == 20 && offsetof(ScanBss, ssid) == 24);
static_assert(offsetof(ScanBss, information_elements) == 40);

extern "C" decltype(&parse_firmware_event) const pectin_link_event = parse_firmware_event;
extern "C" decltype(&parse_scan_bss) const pectin_link_scan_bss = parse_scan_bss;
extern "C" decltype(&unicast_bssid) const pectin_link_unicast = unicast_bssid;
extern "C" decltype(&parse_sae_request) const pectin_link_auth = parse_sae_request;
extern "C" decltype(&sae_event_body) const pectin_link_auth_body = sae_event_body;
extern "C" decltype(&parse_bdc) const pectin_link_bdc = parse_bdc;
static_assert(sizeof(SdpcmHeader) == 8 && alignof(SdpcmHeader) == 2);
static_assert(offsetof(SdpcmHeader, size) == 0 && offsetof(SdpcmHeader, channel) == 2);
static_assert(offsetof(SdpcmHeader, offset) == 3 && offsetof(SdpcmHeader, credit) == 4);
static_assert(offsetof(SdpcmHeader, flow) == 5 && offsetof(SdpcmHeader, descriptor) == 6);
static_assert(sizeof(SdpcmGlom) == 136 && alignof(SdpcmGlom) == 4);
static_assert(offsetof(SdpcmGlom, segments) == 0 && offsetof(SdpcmGlom, count) == 128);
static_assert(offsetof(SdpcmGlom, bytes) == 132);
extern "C" decltype(&parse_sdpcm_header) const pectin_link_parse = parse_sdpcm_header;
extern "C" decltype(&sdpcm_remaining) const pectin_link_remaining = sdpcm_remaining;
extern "C" decltype(&parse_sdpcm_glom_descriptor) const pectin_link_descriptor = parse_sdpcm_glom_descriptor;
extern "C" decltype(&validate_sdpcm_glom) const pectin_link_validate = validate_sdpcm_glom;
extern "C" decltype(&sdpcm_glom_subframe) const pectin_link_subframe = sdpcm_glom_subframe;
extern "C" decltype(&pack_bcdc) const pectin_link_bcdc = pack_bcdc;
extern "C" decltype(&match_bcdc) const pectin_link_match = match_bcdc;
extern "C" decltype(&pack_sdpcm_control) const pectin_link_header = pack_sdpcm_control;
extern "C" decltype(&eapol_frame) const pectin_link_eapol = eapol_frame;
extern "C" decltype(&flow_stopped) const pectin_link_priority = flow_stopped;
extern "C" decltype(&pack_station_data) const pectin_link_data = pack_station_data;
#endif

} // namespace pectin::wifi
