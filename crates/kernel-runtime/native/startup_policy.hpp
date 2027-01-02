#pragma once

#include "darwin_abi.hpp"
#include "display_bcm2712.hpp"
#include "addon_slot.h"

namespace pectin {

struct RootActions {
    bool report_media, publish_uuid, start_services;
};

static_assert(sizeof(int) == 4 && sizeof(unsigned) == 4);
static_assert(sizeof(RootActions) == 3 && alignof(RootActions) == 1);
static_assert(offsetof(RootActions, report_media) == 0);
static_assert(offsetof(RootActions, publish_uuid) == 1 && offsetof(RootActions, start_services) == 2);
static_assert(static_cast<uint32_t>(display::ScanoutResult::kOk) == 0);
static_assert(static_cast<uint32_t>(display::ScanoutResult::kUnavailable) == 1);
static_assert(static_cast<uint32_t>(display::ScanoutResult::kBusy) == 2);
static_assert(static_cast<uint32_t>(display::ScanoutResult::kBadState) == 3);
static_assert(sizeof(addon_host) == 64 && alignof(addon_host) == 8);
static_assert(offsetof(addon_host, bytes) == 0 && offsetof(addon_host, name) == 8);
static_assert(offsetof(addon_host, kext_lock) == 16 && offsetof(addon_host, scanout_view) == 24);
static_assert(offsetof(addon_host, scanout_target) == 32 && offsetof(addon_host, scanout_flip) == 40);
static_assert(offsetof(addon_host, scanout_release) == 48 && offsetof(addon_host, monitor) == 56);
static_assert(sizeof(addon_scanout) == 64 && alignof(addon_scanout) == 8);
static_assert(offsetof(addon_scanout, width) == 8 && offsetof(addon_scanout, flip) == 20);

extern "C" {
// One-time peripheral startup publishes this flag before allocating BLTH.
void pectin_runtime_enable_bluetooth() noexcept;
void pectin_startup_zero_sites(uint64_t *sites) noexcept;
// The serial startup path lends its flag exclusively until this call returns.
bool pectin_startup_take_discovery(bool *pending) noexcept;
bool pectin_startup_board_enabled(bool present, int enabled) noexcept;
RootActions pectin_startup_root_actions(bool has_name, unsigned capacity, int status) noexcept;
IOReturn pectin_startup_scanout_target(display::ScanoutResult result, IOReturn success, IOReturn not_ready,
                                      IOReturn busy, IOReturn error) noexcept;
bool pectin_startup_scanout_flip(display::ScanoutResult result) noexcept;
}

} // namespace pectin
