// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox {
struct DisplaySettings;
struct EdidTiming;
}

namespace pectin::display {
struct HvsPlane;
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
enum class Notification : uint8_t { reject, ignore, disarm, not_ready, arm };
enum class ClientRequest : uint8_t { find, find_or_add, register_port, remove };
enum class ClientAction : uint8_t { missing, found, add, reject, disarm_hotplug, disarm_vsync };
struct ClientPlan {
    uint8_t slot;
    ClientAction action;
    uint16_t release;
};
static_assert(sizeof(ClientPlan) == 4 && alignof(ClientPlan) == 2);
static_assert(offsetof(ClientPlan, action) == 1 && offsetof(ClientPlan, release) == 2);
extern "C" {
int32_t pectin_display_port(uint32_t) noexcept;
bool pectin_display_connected_at_boot(bool, uint32_t) noexcept;
EdidId pectin_display_identity(const uint8_t *, uint32_t) noexcept;
bool pectin_display_same_id(EdidId, EdidId) noexcept;
void pectin_display_boot(Monitor *, bool, bool, EdidId) noexcept;
void pectin_display_report(Monitor *, State, EdidId) noexcept;
void pectin_display_first_edid_failed(Monitor *) noexcept;
Event pectin_display_probe(Monitor *, bool, EdidId, uint32_t) noexcept;
bool pectin_display_settled(const Monitor *) noexcept;
uint32_t pectin_display_candidates(Mode, Mode, Mode *) noexcept;
bool pectin_display_needs_scanout(bool, Mode, Mode) noexcept;
uint64_t pectin_display_frame_ticks(uint64_t, uint32_t, uint32_t) noexcept;
ClientPlan pectin_display_client(const void *clients, const void *user, ClientRequest request,
                                 uint32_t type = 0, const void *port = nullptr) noexcept;
Notification pectin_display_notify(uint32_t, uint64_t, bool) noexcept;
}
} // namespace hotplug

struct DisplayModeEntry {
    uint32_t timing_id, width, height, refresh_mhz;
    uint16_t h_blank, h_fp, h_sw, v_blank, v_fp, v_sw;
    uint32_t pclk_hz;
    uint8_t flags, vic;
    bool preferred;
};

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
extern "C" {
uint32_t pectin_display_firmware_size(const mbox::DisplaySettings *, const HvsPlane *, uint32_t) noexcept;
bool pectin_display_disjoint(uint64_t, uint32_t, uint64_t, uint32_t, uint32_t) noexcept;
uint32_t pectin_display_dpi(uint32_t, uint32_t) noexcept;
uint32_t pectin_display_float_bits(uint32_t) noexcept;
hotplug::Mode pectin_display_boot_mode(const char *) noexcept;
uint32_t pectin_display_add_mode(DisplayModeEntry *, uint32_t, ModeLimits, hotplug::Mode, uint32_t, bool,
                                 const mbox::EdidTiming *) noexcept;
uint32_t pectin_display_modes(DisplayModeEntry *, ModeLimits, hotplug::Mode, bool, const mbox::EdidTiming *,
                              hotplug::Mode, uint32_t, const mbox::EdidTiming *, uint32_t) noexcept;
}
} // namespace pectin::display
