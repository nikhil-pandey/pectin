// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin { struct IoMapping; }
namespace pectin::display_link { struct Device; }
namespace pectin::mbox {
namespace property { struct Channel; }
struct EdidTiming;
struct EdidMode;
}

namespace pectin::display {
struct FramebufferDesc;
struct BootHdmiScanout;

enum class HvsSample : uint32_t { control = 0, head = 1, active = 2, frame = 3 };

struct CursorPrimary {
    uint32_t words[8];
    uint32_t head;
    bool restore;
};
static_assert(sizeof(CursorPrimary) == 40 && alignof(CursorPrimary) == 4);
static_assert(offsetof(CursorPrimary, words) == 0 && offsetof(CursorPrimary, head) == 32);
static_assert(offsetof(CursorPrimary, restore) == 36);

struct HvsChannelSnapshot {
    uint32_t control, head, status, list;
};
static_assert(sizeof(HvsChannelSnapshot) == 16 && alignof(HvsChannelSnapshot) == 4);
static_assert(offsetof(HvsChannelSnapshot, control) == 0 && offsetof(HvsChannelSnapshot, head) == 4);
static_assert(offsetof(HvsChannelSnapshot, status) == 8 && offsetof(HvsChannelSnapshot, list) == 12);

struct BootReport {
    enum class Status : uint32_t { ready = 0, metadata = 1, identity = 2, plane = 3, console = 4, overlap = 5 };
    Status status;
    uint32_t item, detail, control;
};
static_assert(sizeof(BootReport) == 16 && alignof(BootReport) == 4);
static_assert(offsetof(BootReport, status) == 0 && offsetof(BootReport, item) == 4);
static_assert(offsetof(BootReport, detail) == 8 && offsetof(BootReport, control) == 12);

struct HvsPlane {
    uint64_t address;
    uint32_t width, height, pitch;
};
static_assert(sizeof(HvsPlane) == 24 && offsetof(HvsPlane, width) == 8 && offsetof(HvsPlane, pitch) == 16);

namespace overscan { struct Sink; }
namespace hotplug {
struct EdidId {
    uint8_t b[10];
    bool valid;
    uint8_t port;
};
struct Monitor;
struct Mode {
    uint32_t w;
    uint32_t h;
};
enum class State : uint8_t;
enum class Event : uint8_t;
struct Schedule {
    uint32_t interval_ms;
    uint8_t ports[2], count;
    bool stand_in;
};
struct Connector {
    Mode desktop;
    uint32_t port, elapsed_ms, edid_len;
    bool secondary, from_ddc, has_edid;
};
struct Observation {
    EdidId id;
    Event event;
    uint8_t id_port;
    bool stand_in, confirm_base;
};
static_assert(sizeof(Schedule) == 8 && alignof(Schedule) == 4);
static_assert(offsetof(Schedule, ports) == 4 && offsetof(Schedule, count) == 6 && offsetof(Schedule, stand_in) == 7);
static_assert(sizeof(Connector) == 24 && alignof(Connector) == 4);
static_assert(offsetof(Connector, port) == 8 && offsetof(Connector, elapsed_ms) == 12);
static_assert(offsetof(Connector, edid_len) == 16 && offsetof(Connector, secondary) == 20);
static_assert(offsetof(Connector, from_ddc) == 21 && offsetof(Connector, has_edid) == 22);
static_assert(sizeof(Observation) == 16 && alignof(Observation) == 1);
static_assert(offsetof(Observation, event) == 12 && offsetof(Observation, id_port) == 13);
static_assert(offsetof(Observation, stand_in) == 14 && offsetof(Observation, confirm_base) == 15);

struct Boot {
    Mode current, requested{};
    bool specified{}, dual{}, secondary{}, captured{};
};
static_assert(sizeof(Boot) == 20 && alignof(Boot) == 4);
static_assert(offsetof(Boot, requested) == 8 && offsetof(Boot, specified) == 16);
static_assert(offsetof(Boot, dual) == 17 && offsetof(Boot, secondary) == 18 && offsetof(Boot, captured) == 19);

enum class TimingStage : uint8_t { primary = 0, dual = 1, fallback = 2, dual_timings = 3, done = 4 };
struct TimingSearch {
    TimingStage stage;
    bool changed{};
    uint8_t next{};
    Mode boot{};
};
static_assert(sizeof(TimingSearch) == 12 && alignof(TimingSearch) == 4);
static_assert(offsetof(TimingSearch, changed) == 1 && offsetof(TimingSearch, next) == 2 &&
              offsetof(TimingSearch, boot) == 4);

struct Scanout {
    Mode boot, current;
    uint32_t previous_port, port, active_clock;
    bool first_edid, firmware, dram, kms_active;
};
struct Plan {
    bool port_switched, replace, reject, check_hvs;
};
struct Record {
    const uint8_t *base, *extension;

    // DDC provides one or two complete blocks. Firmware and add-ons provide
    // just the base. Never borrow the uninitialized tail of the stack buffer.
    static Record from(const uint8_t *bytes, uint32_t len) noexcept {
        return {len >= 128u ? bytes : nullptr, bytes && len >= 256u ? bytes + 128u : nullptr};
    }
};
struct Publication {
    bool changed, reset, secondary;
    Mode before{}, after{};
};
static_assert(sizeof(Scanout) == 32 && alignof(Scanout) == 4);
static_assert(offsetof(Scanout, current) == 8 && offsetof(Scanout, previous_port) == 16);
static_assert(offsetof(Scanout, port) == 20 && offsetof(Scanout, active_clock) == 24);
static_assert(offsetof(Scanout, first_edid) == 28 && offsetof(Scanout, firmware) == 29);
static_assert(offsetof(Scanout, dram) == 30 && offsetof(Scanout, kms_active) == 31);
static_assert(sizeof(Plan) == 4 && alignof(Plan) == 1);
static_assert(offsetof(Plan, replace) == 1 && offsetof(Plan, reject) == 2 && offsetof(Plan, check_hvs) == 3);
static_assert(sizeof(Record) == 16 && alignof(Record) == 8 && offsetof(Record, extension) == 8);
static_assert(sizeof(Publication) == 20 && alignof(Publication) == 4);
static_assert(offsetof(Publication, reset) == 1 && offsetof(Publication, secondary) == 2);
static_assert(offsetof(Publication, before) == 4 && offsetof(Publication, after) == 12);

struct NotifyTable;
using SetAsyncReference = void (*)(uint64_t *, void *, uint64_t, uint64_t, void *);
extern "C" {
bool pectin_display_connected_at_boot(bool, uint32_t) noexcept;
EdidId pectin_display_identity(const uint8_t *, uint32_t) noexcept;
void pectin_display_boot(Monitor *, bool, bool, EdidId, bool require_probe = false) noexcept;
void pectin_display_report(Monitor *, State, EdidId) noexcept;
void pectin_display_first_edid_failed(Monitor *) noexcept;
Event pectin_display_probe(Monitor *, bool, EdidId, uint32_t) noexcept;
Schedule pectin_display_schedule(const Monitor *, const Monitor *peer = nullptr, bool irq = false,
                                 uint32_t last = 0, bool known = false) noexcept;
Observation pectin_display_connector(Monitor *, const Connector *, const uint8_t *head,
                                     const uint8_t *addon) noexcept;
bool pectin_display_boot_timing(const Boot *, const mbox::EdidMode *, mbox::EdidTiming *out) noexcept;
bool pectin_display_hotplug_timing(TimingSearch *, const mbox::EdidMode *, const mbox::EdidTiming *active,
                                   mbox::EdidTiming *out) noexcept;
uint32_t pectin_display_candidates(Mode, Mode, Mode *) noexcept;
Plan pectin_display_scanout_plan(const Scanout *, const mbox::EdidMode *) noexcept;
bool pectin_display_changed(Record previous, Record incoming) noexcept;
uint32_t pectin_display_rebuild(const Publication *, uint32_t base, uint32_t *generation) noexcept;
uint64_t pectin_display_frame_ticks(uint64_t, uint32_t, uint32_t) noexcept;
int32_t pectin_display_register_port(NotifyTable *, void *, uint32_t, void *, void **) noexcept;
uint32_t pectin_display_remove_client(NotifyTable *, void *, void *drop[12]) noexcept;
int32_t pectin_display_set_notify(NotifyTable *, void *, void *, uint64_t, uint64_t, uint32_t,
                                  SetAsyncReference) noexcept;
uint16_t pectin_display_armed(const NotifyTable *, uint32_t) noexcept;
}
} // namespace hotplug

struct DisplayModeEntry {
    uint32_t timing_id, width, height, refresh_mhz;
    uint16_t h_blank, h_fp, h_sw, v_blank, v_fp, v_sw;
    uint32_t pclk_hz;
    uint8_t flags, vic;
    bool preferred;
};

struct HdrSupport {
    bool ready;
    uint8_t peak;
};
struct ModeAdmission {
    uint32_t stride, frame_bytes;
    bool is_hdmi, scdc;
};
struct ModeRequest {
    hotplug::Mode current;
    uint32_t refresh, arg0, arg1, count;
    bool fixed;
};
enum class ModeStatus : uint8_t {
    missing = 0, unsupported = 1, fixed = 2, publish = 3, check_hdr = 4, program = 5
};
struct ModeSelection {
    uint32_t color;
    uint8_t slot, peak;
    ModeStatus status;
};
static_assert(sizeof(HdrSupport) == 2 && alignof(HdrSupport) == 1 && offsetof(HdrSupport, peak) == 1);
static_assert(sizeof(ModeAdmission) == 12 && alignof(ModeAdmission) == 4);
static_assert(offsetof(ModeAdmission, frame_bytes) == 4 && offsetof(ModeAdmission, is_hdmi) == 8);
static_assert(offsetof(ModeAdmission, scdc) == 9);
static_assert(sizeof(ModeRequest) == 28 && alignof(ModeRequest) == 4);
static_assert(offsetof(ModeRequest, refresh) == 8 && offsetof(ModeRequest, arg0) == 12);
static_assert(offsetof(ModeRequest, arg1) == 16 && offsetof(ModeRequest, count) == 20);
static_assert(offsetof(ModeRequest, fixed) == 24);
static_assert(sizeof(ModeSelection) == 8 && alignof(ModeSelection) == 4);
static_assert(offsetof(ModeSelection, slot) == 4 && offsetof(ModeSelection, peak) == 5);
static_assert(offsetof(ModeSelection, status) == 6);

struct ModeLimits {
    uint32_t base;
    uint16_t max_tmds;
    bool has_edid, scdc;
};
static_assert(sizeof(DisplayModeEntry) == 36 && alignof(DisplayModeEntry) == 4);
static_assert(offsetof(DisplayModeEntry, width) == 4 && offsetof(DisplayModeEntry, refresh_mhz) == 12);
static_assert(offsetof(DisplayModeEntry, h_blank) == 16 && offsetof(DisplayModeEntry, pclk_hz) == 28);
static_assert(offsetof(DisplayModeEntry, flags) == 32 && offsetof(DisplayModeEntry, preferred) == 34);
static_assert(sizeof(ModeLimits) == 8 && offsetof(ModeLimits, max_tmds) == 4 && offsetof(ModeLimits, scdc) == 7);

struct FramebufferInfo {
    uint64_t phys_addr;
    uint32_t size;
    uint32_t width;
    uint32_t height;
    uint32_t virtual_height;
    uint32_t pitch;
    uint32_t depth;
};

// Last framebuffer property reply, including failed attempts.
struct FbAllocDiag {
    uint32_t req_w, req_h, double_buffer, call_ok;
    uint32_t msg_code;                 /* 0x80000000 = processed */
    uint32_t phys_rc, phys_w, phys_h;  /* set physical WH tag: response code, width, height */
    uint32_t alloc_rc, alloc_base, alloc_size, pitch;
};

static_assert(sizeof(FramebufferInfo) == 32 && alignof(FramebufferInfo) == 8);
static_assert(offsetof(FramebufferInfo, phys_addr) == 0 && offsetof(FramebufferInfo, size) == 8);
static_assert(offsetof(FramebufferInfo, width) == 12 && offsetof(FramebufferInfo, height) == 16);
static_assert(offsetof(FramebufferInfo, virtual_height) == 20);
static_assert(offsetof(FramebufferInfo, pitch) == 24 && offsetof(FramebufferInfo, depth) == 28);
static_assert(sizeof(FbAllocDiag) == 48 && alignof(FbAllocDiag) == 4);
static_assert(offsetof(FbAllocDiag, req_w) == 0 && offsetof(FbAllocDiag, req_h) == 4);
static_assert(offsetof(FbAllocDiag, double_buffer) == 8 && offsetof(FbAllocDiag, call_ok) == 12);
static_assert(offsetof(FbAllocDiag, msg_code) == 16 && offsetof(FbAllocDiag, phys_rc) == 20);
static_assert(offsetof(FbAllocDiag, phys_w) == 24 && offsetof(FbAllocDiag, phys_h) == 28);
static_assert(offsetof(FbAllocDiag, alloc_rc) == 32 && offsetof(FbAllocDiag, alloc_base) == 36);
static_assert(offsetof(FbAllocDiag, alloc_size) == 40 && offsetof(FbAllocDiag, pitch) == 44);

struct BootConnector {
    uint32_t id;
    int32_t port;
};
struct BootConsole {
    uint64_t address, stride, width, height, depth;
};
struct BootChoice {
    hotplug::Mode mode;
    bool adopt;
};
static_assert(sizeof(BootConnector) == 8 && alignof(BootConnector) == 4);
static_assert(offsetof(BootConnector, id) == 0 && offsetof(BootConnector, port) == 4);
static_assert(sizeof(BootConsole) == 40 && alignof(BootConsole) == 8);
static_assert(offsetof(BootConsole, address) == 0 && offsetof(BootConsole, stride) == 8);
static_assert(offsetof(BootConsole, width) == 16 && offsetof(BootConsole, height) == 24);
static_assert(offsetof(BootConsole, depth) == 32);
static_assert(sizeof(BootChoice) == 12 && alignof(BootChoice) == 4);
static_assert(offsetof(BootChoice, mode) == 0 && offsetof(BootChoice, adopt) == 8);

extern "C" {
bool pectin_display_allocate(const mbox::property::Channel *, hotplug::Mode requested, bool boot,
                             FramebufferInfo *frame, FbAllocDiag *diagnostic) noexcept;
bool pectin_display_firmware_edid(const mbox::property::Channel *, uint8_t block[128]) noexcept;
bool pectin_display_blank(const mbox::property::Channel *, bool selected, uint32_t index, bool blank) noexcept;
uint32_t pectin_display_count(const mbox::property::Channel *) noexcept;
BootConnector pectin_display_primary(const mbox::property::Channel *) noexcept;
BootChoice pectin_display_boot_choice(const mbox::property::Channel *, const display_link::Device *,
                                      const BootConsole *, hotplug::Mode boot, hotplug::Mode preferred,
                                      uint32_t count) noexcept;
void pectin_display_firmware_flip(const mbox::property::Channel *, bool wait, uint32_t y) noexcept;
BootReport pectin_display_boot_scanouts(const IoMapping *, const mbox::property::Channel *,
                                         uint32_t primary, const FramebufferDesc *, uint32_t page,
                                         BootHdmiScanout *outputs) noexcept;
uint32_t pectin_display_hvs_sample(const IoMapping *, bool later, uint32_t index, HvsSample field) noexcept;
HvsChannelSnapshot pectin_display_cursor_snapshot(const IoMapping *, bool later, uint32_t index) noexcept;
bool pectin_display_cursor_primary(const IoMapping *, const HvsChannelSnapshot *, uint32_t framebuffer,
                                    uint32_t second, uint32_t *last, CursorPrimary *primary) noexcept;
HvsChannelSnapshot pectin_display_c0_snapshot(const IoMapping *, uint32_t port) noexcept;
bool pectin_display_c0_plane(const IoMapping *, uint32_t port, const HvsChannelSnapshot *, HvsPlane *) noexcept;
bool pectin_display_cursor_slots_free(const IoMapping *, bool secondary_dram, uint32_t secondary_port) noexcept;
uint32_t pectin_display_dpi(uint32_t, uint32_t) noexcept;
uint32_t pectin_display_float_bits(uint32_t) noexcept;
hotplug::Mode pectin_display_boot_mode(const char *) noexcept;
void pectin_display_ioav_timing(const DisplayModeEntry *, const overscan::Sink *, uint32_t words[20]) noexcept;
HdrSupport pectin_display_hdr(const mbox::EdidMode *, uint32_t pixels) noexcept;
ModeAdmission pectin_display_admit(mbox::EdidTiming *, const mbox::EdidMode *) noexcept;
ModeSelection pectin_display_select(const ModeRequest *, const DisplayModeEntry *, const mbox::EdidMode *) noexcept;
ModeStatus pectin_display_runtime_timing(const ModeSelection *, const DisplayModeEntry *, const mbox::EdidMode *,
                                         bool hdr, mbox::EdidTiming *out) noexcept;
uint32_t pectin_display_add_mode(DisplayModeEntry *, uint32_t, ModeLimits, hotplug::Mode, uint32_t, bool,
                                 const mbox::EdidTiming *) noexcept;
uint32_t pectin_display_modes(DisplayModeEntry *, ModeLimits, hotplug::Mode, bool, const mbox::EdidTiming *,
                              hotplug::Mode, uint32_t, const mbox::EdidTiming *, uint32_t) noexcept;
}
} // namespace pectin::display
