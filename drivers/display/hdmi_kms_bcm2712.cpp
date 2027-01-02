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
#include "phy_sequence.hpp"
#include "output_signal.hpp"
#include "pixel_pipeline.hpp"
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
namespace link = phy_sequence;
static_assert(sizeof(calc::kLaneProfiles) / sizeof(calc::kLaneProfiles[0]) == 3);

static_assert(device::hdmi0.reset_selector < 32 && device::hdmi1.reset_selector < 32 &&
              device::hdmi0.reset_selector != device::hdmi1.reset_selector);
static_assert(device::pixelvalve0.size >= pixel_pipeline::valve_bytes &&
              device::pixelvalve1.size >= pixel_pipeline::valve_bytes);
static_assert(device::hdmi0.phy.size == device::hdmi1.phy.size &&
              device::hdmi0.rm.size == device::hdmi1.rm.size);

// The Rust PHY program checks all locations, both gates and the 17,003 us delay budget.
static_assert(device::hdmi0.phy.size == 0x300 && device::hdmi0.rm.size == 0x80);
static_assert(sizeof(link::pll) / sizeof(link::pll[0]) == 9);
static_assert([] {
    constexpr const device::HdmiResources* ports[] = {&device::hdmi0, &device::hdmi1};
    for (const auto* port : ports) {
        if (port->hdmi.size < pixel_pipeline::hdmi_bytes ||
            port->dvp.size < pixel_pipeline::dvp_bytes ||
            port->csc.size < pixel_pipeline::csc_bytes) return false;
    }
    return true;
}());
static_assert(hdmi_phy::reference == 0x2036 && hdmi_phy::post == 9);
static_assert(sizeof(calc::LaneDrive) == 8 && alignof(calc::LaneDrive) == 4);
static_assert(offsetof(calc::LaneDrive, data) == 0 && offsetof(calc::LaneDrive, clock) == 4);

static bool run_phy(const MmioRegion& phy, const MmioRegion& rm,
                    const transmit_values::Plan *plan) noexcept {
    const display_link::Phy io{
        &phy, &rm,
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
    return pectin_display_phy(&io, plan, &calc::kLaneProfiles, &link::pll);
}

static void power_down(const MmioRegion& phy) noexcept {
    (void)run_phy(phy, phy, nullptr);
}

[[nodiscard]] static bool power_up(const MmioRegion& phy, const MmioRegion& rm,
                                   const transmit_values::Plan& plan) noexcept {
    return run_phy(phy, rm, &plan);
}

} // namespace pectin::hdmi_kms::native

// Keep both ports under a single lock and one shared clock reservation.
#include "output_completion.hpp"
#include "output_engine.hpp"
#include "display_session.hpp"
