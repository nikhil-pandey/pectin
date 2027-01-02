// SPDX-License-Identifier: MIT
#pragma once
#include "hdmi_access.hpp"
#include "hvs_plane.hpp"
#include "paired_start.hpp"
#include "receiver_gate.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::hdmi_kms::native {

using display_link::ClockPeer;
static_assert(mbox::kClkM2mc == 13 && mbox::kClkPixelBvb == 14 && mbox::kClkDisp == 16);

static display_link::Storage storage(const BootTarget& target) noexcept {
    return {target.address, target.stride, target.slot, target.timing.height};
}

static bool prepare_output(uint32_t port, const BootTarget& target,
                           board_mode::Values& values) noexcept {
    // The encoder projects high address bits, pitch and list position.
    // Reject any loss before asking it to build the hardware image.
    if (!pectin_display_storage_fits(storage(target))) return false;

    const auto& t = target.timing;
    const bool capable = target.hdmi && target.scdc;
    if (!display_guard::permits(t.link_hz(), 0, capable)) return false;
    constexpr unsigned profiles = 3; // link/phy.rs checks all three lane profiles.
    return board_mode::prepare({
        calc::raster_input(t), target.address, target.stride, port, target.slot,
        display::hvs::context, profiles, t.link_hz(), t.vic, state.chip == 0x54, target.hdmi, capable,
        t.hdr_peak != 0
    }, values);
}

static bool separate(const BootTarget& a, const BootTarget& b) noexcept {
    return pectin_display_separate(storage(a), storage(b));
}

static bool retire_output(uint32_t port, ModeSetResult& out) noexcept {
    const bool stopped = stop_output(port);
    out.waits.record(ModeWaits::valve_stop, stopped);
    return stopped;
}

class Session {
    hdmi_access::Guard lock;

public:
    bool read_boot_u32(const char* key, uint32_t& value) const noexcept {
        return lock && kpi_PE_parse_boot_argn(key, &value, sizeof(value));
    }

    Session& bank() noexcept { return *this; }

    bool query(bool enable) const noexcept {
        if (!lock || !enable) return false;
        if (!state.chip) {
            auto& hvs = state.regions.shared().hvs;
            constexpr auto range = bcm2712_resources::hvs;
            if (!hvs.valid() && (!hvs.map(range.base, range.size) || !hvs.valid()))
                return false;
            state.chip = static_cast<uint8_t>(hvs.rd32(0));
        }
        return (state.chip == 0x53 || state.chip == 0x54) &&
               state.regions.acquire_shared(DisplaySilicon::bcm2712);
    }

    bool request(bool enable, uint32_t port) const noexcept {
        return port < 2 && query(enable) &&
               state.regions.acquire(DisplaySilicon::bcm2712, port);
    }

    bool stop(uint32_t port) const noexcept { return stop_output(port); }

    bool apply(uint32_t port, const mbox::EdidTiming& t, uint64_t address, uint32_t stride,
               uint32_t slot, bool hdmi, bool scdc, ModeSetResult& out,
               void (*before_program)() noexcept) const noexcept {
        board_mode::Values values{};
        if (!prepare_output(port, {t, address, stride, slot, hdmi, scdc}, values))
            return false;

        const auto other = port ^ 1u;
        const auto peer = state.firmware[other] ? ClockPeer::firmware :
                          state.rate[other] ? ClockPeer::native : ClockPeer::untracked;
        const auto* mailbox = mbox::board_channel();
        const auto plan = pectin_display_prepare_clocks(mailbox, t.link_hz(), peer, state.rate[other]);
        if (!plan.first) return false;

        if (before_program) before_program();
        if (retire_output(port, out) && pectin_display_apply_clocks(mailbox, plan))
            start_output(port, t, hdmi, values, out);
        return true;
    }
};

} // namespace pectin::hdmi_kms::native

namespace pectin::hdmi_kms {
static native::Session acquire_display_manager() noexcept { return {}; }
} // namespace pectin::hdmi_kms

#include "hdmi_kms_entrypoints.inc"

namespace pectin::hdmi_kms {

void retain_firmware_clocks() noexcept {
    // Serialized boot, before exposing either port to modesetting.
    native::state.firmware[0] = native::state.firmware[1] = true;
}

void receiver_detached(uint32_t port) noexcept {
    hdmi_access::Guard lock;
    if (lock && port < 2) native::state.sinks[port].detach();
}

bool set_boot_pair(uint32_t primary, const BootTarget (&targets)[2],
                   ModeSetResult (&results)[2]) noexcept {
    using namespace native;
    auto scope = acquire_display_manager();
    mem_zero(results, sizeof(results));
    if (primary >= 2 || !scope.query(display_boot_enabled(scope)) ||
        (state.chip != 0x53 && state.chip != 0x54) ||
        !state.firmware[0] || !state.firmware[1])
        return false;

    board_mode::Values values[2]{};
    for (unsigned i = 0; i < 2; ++i) {
        const auto& t = targets[i];
        if (t.stride != ((t.timing.width * 4u + 63u) & ~63u) ||
            !scope.request(true, primary ^ i) || !prepare_output(primary ^ i, t, values[i]))
            return false;
    }
    if (!separate(targets[0], targets[1])) return false;

    const auto a = targets[0].timing.link_hz();
    const auto b = targets[1].timing.link_hz();
    const auto* mailbox = mbox::board_channel();
    const auto plan = pectin_display_prepare_clocks(mailbox, a, ClockPeer::paired, b);
    const auto result = paired_start::run(plan.first != 0,
        [&](unsigned i) noexcept { return retire_output(primary ^ i, results[i]); },
        [&]() noexcept { return pectin_display_apply_clocks(mailbox, plan); },
        [&](unsigned i) noexcept {
            start_output(primary ^ i, targets[i].timing, targets[i].hdmi, values[i], results[i]);
            return results[i].ok;
        });

    if (result != paired_start::Result::complete)
        results[0].ok = results[1].ok = false;
    return result != paired_start::Result::rejected;
}

} // namespace pectin::hdmi_kms
