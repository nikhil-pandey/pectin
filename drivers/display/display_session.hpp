// SPDX-License-Identifier: MIT
#pragma once
#include "hdmi_access.hpp"
#include "hvs_plane.hpp"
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
        display::hvs::context, profiles, t.link_hz(), t.vic, engine.chip == 0x54, target.hdmi, capable,
        t.hdr_peak != 0
    }, values);
}

static bool separate(const BootTarget& a, const BootTarget& b) noexcept {
    return pectin_display_separate(storage(a), storage(b));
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
        if (!engine.chip) {
            auto& hvs = regions.shared().hvs;
            constexpr auto range = bcm2712_resources::hvs;
            if (!hvs.valid() && (!hvs.map(range.base, range.size) || !hvs.valid()))
                return false;
            engine.chip = static_cast<uint8_t>(hvs.rd32(0));
        }
        return (engine.chip == 0x53 || engine.chip == 0x54) &&
               regions.acquire_shared(DisplaySilicon::bcm2712);
    }

    bool request(bool enable, uint32_t port) const noexcept {
        return port < 2 && query(enable) &&
               regions.acquire(DisplaySilicon::bcm2712, port);
    }

    bool stop(uint32_t port) const noexcept {
        if (!regions.ready(port)) return false;
        MmioRegion ddc{};
        const auto io = port_io(port, ddc);
        return pectin_display_stop(&engine, &io, port);
    }

    bool apply(uint32_t port, const mbox::EdidTiming& t, uint64_t address, uint32_t stride,
               uint32_t slot, bool hdmi, bool scdc, ModeSetResult& out,
               void (*before_program)() noexcept) const noexcept {
        const BootTarget target{t, address, stride, slot, hdmi, scdc};
        board_mode::Values values{};
        if (!prepare_output(port, target, values)) return false;

        const auto& other = engine.ports[port ^ 1u];
        const auto peer = other.firmware ? ClockPeer::firmware :
                          other.rate ? ClockPeer::native : ClockPeer::untracked;
        const auto* mailbox = mbox::board_channel();
        const auto plan = pectin_display_prepare_clocks(mailbox, t.link_hz(), peer, other.rate);
        if (!plan.first) return false;

        if (before_program) before_program();
        MmioRegion ddc{};
        const bool ready = regions.ready(port);
        const auto io = ready ? port_io(port, ddc) : display_link::Phy{};
        display_link::Output output{ready ? &io : nullptr, &target, &values, &out};
        return pectin_display_drive(&engine, port, mailbox, plan, &output, nullptr);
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
    native::engine.ports[0].firmware = native::engine.ports[1].firmware = true;
}

void receiver_detached(uint32_t port) noexcept {
    hdmi_access::Guard lock;
    if (lock && port < 2) native::engine.ports[port].sink = {};
}

bool set_boot_pair(uint32_t primary, const BootTarget (&targets)[2],
                   ModeSetResult (&results)[2]) noexcept {
    using namespace native;
    auto scope = acquire_display_manager();
    mem_zero(results, sizeof(results));
    if (primary >= 2 || !scope.query(display_boot_enabled(scope)) ||
        (engine.chip != 0x53 && engine.chip != 0x54) ||
        !engine.ports[0].firmware || !engine.ports[1].firmware)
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
    // Both requests succeeded with the lock held, so the acquired mappings
    // remain live through both stops, the clock change and both restarts.
    MmioRegion ddc[2]{};
    const auto first_io = port_io(primary, ddc[0]);
    const auto second_io = port_io(primary ^ 1u, ddc[1]);
    display_link::Output first{&first_io, &targets[0], &values[0], &results[0]};
    display_link::Output second{&second_io, &targets[1], &values[1], &results[1]};
    return pectin_display_drive(&engine, primary, mailbox, plan, &first, &second);
}

} // namespace pectin::hdmi_kms
