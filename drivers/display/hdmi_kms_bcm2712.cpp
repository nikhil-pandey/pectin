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
#include "ordered_ops.hpp"
#include "packet_transfer.hpp"
#include "paired_start.hpp"
#include "producer_stop.hpp"
#include "receiver_gate.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"
#include "../../crates/driver-display/native/sink.hpp"
#include "startup_report.hpp"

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

static bool run_phy(const DisplayPort<MmioRegion>& local, const board_mode::Values *values,
                    bool ten_bits) noexcept {
    const display_link::Phy io{
        &local.phy, &local.rm, &local.hdmi, &local.dvp, &local.pixelvalve, &local.csc,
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
    };
    return pectin_display_phy(&io, values ? &values->plan : nullptr,
                              values ? &values->image : nullptr, ten_bits);
}

} // namespace pectin::hdmi_kms::native

// Keep both ports under a single lock and one shared clock reservation.
#include "output_completion.hpp"
#include "output_engine.hpp"
#include "display_session.hpp"
