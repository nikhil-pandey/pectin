// SPDX-License-Identifier: MIT
#include "hdmi_kms_bcm2712.hpp"
#include "platform.hpp"
#include "vma2_kpi.hpp"
#include "hdmi_access.hpp"
#include "io_sync.hpp"
#include "display_apertures.hpp"
#include "board_mode.hpp"
#include "descriptor_setup.hpp"
#include "hvs_plane.hpp"
#include "hdmi_clock_bcm2712.hpp"
#include "output_signal.hpp"
#include "paired_start.hpp"
#include "receiver_gate.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"
#include "../../crates/driver-display/native/sink.hpp"

namespace pectin::hdmi_kms::native {

// Both ports share a lock. A missing firmware rate does not mean the port is idle.
struct State {
    DisplayApertures<MmioRegion> regions;
    SinkHandshake sinks[2]{SinkHandshake{0}, SinkHandshake{1}};
    descriptor_setup::Setup<5> setup;
    uint32_t rate[2]{};
    bool firmware[2]{};
    uint8_t chip{};
};
static constinit State state{};

namespace device = bcm2712_resources;

static_assert(device::hdmi0.reset_selector < 32 && device::hdmi1.reset_selector < 32 &&
              device::hdmi0.reset_selector != device::hdmi1.reset_selector);
static_assert(device::pixelvalve0.size >= 0x100 && device::pixelvalve1.size >= 0x100);
static_assert(device::hdmi0.phy.size == device::hdmi1.phy.size &&
              device::hdmi0.rm.size == device::hdmi1.rm.size);

// The Rust PHY program checks all locations, both gates and the 17,003 us delay budget.
static_assert(device::hdmi0.phy.size == 0x300 && device::hdmi0.rm.size == 0x80);
static_assert([] {
    constexpr const device::HdmiResources* ports[] = {&device::hdmi0, &device::hdmi1};
    for (const auto* port : ports) {
        if (port->hdmi.size < 0x300 || port->dvp.size < 0x200 || port->csc.size < 0x80)
            return false;
    }
    return true;
}());
static_assert(hdmi_phy::reference == 0x2036 && hdmi_phy::post == 9);
static_assert(device::hd.size == 0x100 && device::hdmi0.packet.size == 0x200 &&
              device::hdmi1.packet.size == 0x200 && device::hdmi0.hdmi.size == device::hdmi1.hdmi.size);
static_assert(calc::AviLocation::mask == 4 && calc::AviLocation::byte_offset == 2 * 36);
static_assert(calc::HdrLocation::mask == 128 && calc::HdrLocation::byte_offset == 7 * 36);
static_assert(sizeof(ModeWaits) == 2 && alignof(ModeWaits) == 1);
static_assert(offsetof(ModeWaits, checked) == 0 && offsetof(ModeWaits, expired) == 1);
static_assert(ModeWaits::valve_stop == 1 && ModeWaits::scheduler == 2 &&
              ModeWaits::avi_idle == 4 && ModeWaits::avi_active == 8 && ModeWaits::alignment == 16);

static bool run_phy(uint32_t port, display_link::Start *start) noexcept {
    const auto& local = state.regions.local(port);
    const auto& shared = state.regions.shared();
    const display_link::Phy io{
        &local.phy, &local.rm, &local.hdmi, &local.dvp, &local.pixelvalve, &local.csc,
        &shared.hd, &local.packet, &shared.hvs,
        [](const void *region) noexcept {
            return static_cast<const MmioRegion *>(region)->valid();
        },
        [](const void *region, uint32_t offset, uint32_t value) noexcept {
            static_cast<const MmioRegion *>(region)->wr32(offset, value);
        },
        [](const void *region, uint32_t offset, uint32_t *value) noexcept {
            const auto& mapping = *static_cast<const MmioRegion *>(region);
            if (!mapping.valid()) return false;
            *value = mapping.rd32(offset);
            return true;
        },
        [](uint32_t us) noexcept { udelay(us); },
        [](uint32_t ms) noexcept { kpi_IOSleep(ms); },
        [](uint32_t port) noexcept {
            klog("[pectin:kms] port %u: no confirmation for the HDR metadata\n", port);
        },
    };
    return pectin_display_phy(&io, port, state.chip == 0x54, start);
}

} // namespace pectin::hdmi_kms::native

// Keep both ports under a single lock and one shared clock reservation.
#include "output_engine.hpp"
#include "display_session.hpp"
