// SPDX-License-Identifier: MIT
#include "hdmi_kms_bcm2712.hpp"
#include "platform.hpp"
#include "vma2_kpi.hpp"
#include "hdmi_access.hpp"
#include "io_sync.hpp"
#include "bcm2712_resources.hpp"
#include "core_positions.hpp"
#include "bus_contract.hpp"
#include "hvs_plane.hpp"
#include "hdmi_clock_bcm2712.hpp"
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::hdmi_kms::native {

// Both ports share a lock. A missing firmware rate does not mean the port is idle.
struct PortRegions {
    MmioRegion pixelvalve, hdmi, dvp, phy, rm, packet, csc;
};
static constinit MmioRegion hvs{}, hd{}, controller{};
static constinit PortRegions ports[2]{};
static constinit display_link::Engine engine{};

namespace device = bcm2712_resources;

static constexpr display_link::Window window(MmioRegion& region, device::Interval range) noexcept {
    return {&region, range.base, range.size};
}

static bool valid(const void *region) noexcept {
    return static_cast<const MmioRegion *>(region)->valid();
}

static constexpr display_link::Apertures apertures{
    {window(hvs, device::hvs), window(hd, device::hd), window(controller, device::dvp_controller)},
    {
        {window(ports[0].pixelvalve, device::pixelvalve0),
         window(ports[0].hdmi, device::hdmi0.hdmi), window(ports[0].dvp, device::hdmi0.dvp),
         window(ports[0].phy, device::hdmi0.phy), window(ports[0].rm, device::hdmi0.rm),
         window(ports[0].packet, device::hdmi0.packet), window(ports[0].csc, device::hdmi0.csc)},
        {window(ports[1].pixelvalve, device::pixelvalve1),
         window(ports[1].hdmi, device::hdmi1.hdmi), window(ports[1].dvp, device::hdmi1.dvp),
         window(ports[1].phy, device::hdmi1.phy), window(ports[1].rm, device::hdmi1.rm),
         window(ports[1].packet, device::hdmi1.packet), window(ports[1].csc, device::hdmi1.csc)},
    },
    valid,
    [](void *region, const IoPages *pages, uint32_t bytes) noexcept {
        return static_cast<MmioRegion *>(region)->map_pages(*pages, bytes);
    },
    []() noexcept { return hvs.rd32(0); },
    kpi_PE_parse_boot_argn,
};

// Preserve the native mapping identities exercised by hdmi_kms_notify_test.cpp
// at 2160ada4. Rust checks each failed acquisition and retry in this order.
static_assert([] {
    constexpr auto matches = [](const display_link::Window& view, const MmioRegion& region,
                                device::Interval bank) {
        return view.region == &region && view.base == bank.base && view.bytes == bank.size;
    };
    if (!matches(apertures.shared[0], hvs, device::hvs) ||
        !matches(apertures.shared[1], hd, device::hd) ||
        !matches(apertures.shared[2], controller, device::dvp_controller)) return false;
    for (uint32_t port = 0; port < 2; ++port) {
        const auto& h = port ? device::hdmi1 : device::hdmi0;
        const auto& valve = port ? device::pixelvalve1 : device::pixelvalve0;
        const auto& views = apertures.ports[port];
        const auto& local = ports[port];
        bus_contract::Resource ddc{};
        if (!bus_contract::lookup(port, ddc) || ddc.size != 0x58 ||
            ddc.base != (port ? 0x107d508280 : 0x107d508200) ||
            !matches(views[0], local.pixelvalve, valve) ||
            !matches(views[1], local.hdmi, h.hdmi) ||
            !matches(views[2], local.dvp, h.dvp) ||
            !matches(views[3], local.phy, h.phy) ||
            !matches(views[4], local.rm, h.rm) ||
            !matches(views[5], local.packet, h.packet) ||
            !matches(views[6], local.csc, h.csc)) return false;
    }
    return true;
}());

static_assert(device::hdmi0.reset_selector == 1 && device::hdmi1.reset_selector == 2);
static_assert(device::dvp_controller.size == 0x10 && device::hvs.size == 0x1a000);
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
static_assert(mbox::kClkM2mc == 13 && mbox::kClkPixelBvb == 14 && mbox::kClkDisp == 16);
static_assert(display::hvs::context == 0xc0c0c0c0u);
static_assert(packet::Slot<2, 2>::mask == 4 && packet::Slot<2, 2>::byte_offset == 2 * 36);
static_assert(packet::Slot<7, 7>::mask == 128 && packet::Slot<7, 7>::byte_offset == 7 * 36);
static_assert(sizeof(ModeWaits) == 2 && alignof(ModeWaits) == 1);
static_assert(offsetof(ModeWaits, checked) == 0 && offsetof(ModeWaits, expired) == 1);
static_assert(ModeWaits::valve_stop == 1 && ModeWaits::scheduler == 2 &&
              ModeWaits::avi_idle == 4 && ModeWaits::avi_active == 8 && ModeWaits::alignment == 16);

static_assert(sizeof(ModeSetResult) == 52 && alignof(ModeSetResult) == 4);
static_assert(offsetof(ModeSetResult, ok) == 0 && offsetof(ModeSetResult, hvs_d0) == 1);
static_assert(offsetof(ModeSetResult, waits) == 2 && offsetof(ModeSetResult, vco_div) == 4);
static_assert(offsetof(ModeSetResult, rm_offset) == 8 && offsetof(ModeSetResult, pclk_hz) == 12);
static_assert(offsetof(ModeSetResult, hvs_ctrl0) == 16 && offsetof(ModeSetResult, hvs_primary) == 20);

static_assert(sizeof(BootTarget) == 56 && alignof(BootTarget) == 8);
static_assert(offsetof(BootTarget, timing) == 0 && offsetof(BootTarget, address) == 32);
static_assert(offsetof(BootTarget, stride) == 40 && offsetof(BootTarget, slot) == 44);
static_assert(offsetof(BootTarget, hdmi) == 48 && offsetof(BootTarget, scdc) == 49);
static_assert(mbox::kEdidFlagHPos == 4 && mbox::kEdidFlagVPos == 8);
static constexpr display_link::Device session{&engine, &apertures, &hdmi_access::mutex, mbox::board_channel};

static void report(uint32_t port, const mbox::EdidTiming *timing, uint8_t chip,
                   const ModeSetResult *result, bool high, bool acknowledged) noexcept {
    const auto& t = *timing;
    const auto& out = *result;
    klog("[pectin:kms] port %u %ux%u %u mHz pixel %u kHz chip %02x div %u mult %u "
         "SCDC required %u accepted %u ctrl0 %08x hdr %u\n",
         port, t.width, t.height, t.refresh_mhz, t.pclk_hz / 1000, chip,
         out.vco_div, out.rm_offset, high, acknowledged, out.hvs_ctrl0,
         unsigned(t.hdr_peak));
}

static display_link::Phy port_io(uint32_t port, MmioRegion& ddc) noexcept {
    const auto& local = ports[port];
    bus_contract::Resource bus{};
    (void)bus_contract::lookup(port, bus);
    return {
        &local.phy, &local.rm, &local.hdmi, &local.dvp, &local.pixelvalve, &local.csc,
        &hd, &local.packet, &hvs, &controller, valid,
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
        platform::dsb_sy,
        bus.base, &ddc, mbox::scdc_region, now_usec, report,
    };
}

// Each synchronous transaction keeps a private DDC controller snapshot.
// Building this table only takes addresses, without reading the mappings.
struct PortIo {
    MmioRegion ddc{};
    display_link::Phy io{};
    explicit PortIo(uint32_t port) noexcept {
        if (port < 2) io = port_io(port, ddc);
    }
    PortIo(const PortIo&) = delete;
    PortIo& operator=(const PortIo&) = delete;
    const display_link::Phy *get() const noexcept { return io.hdmi ? &io : nullptr; }
};

} // namespace pectin::hdmi_kms::native

namespace pectin::hdmi_kms {

void retain_firmware_clocks() noexcept {
    // Serialized boot, before exposing either port to modesetting.
    native::engine.ports[0].firmware = native::engine.ports[1].firmware = true;
}

void receiver_detached(uint32_t port) noexcept {
    pectin_display_detached(&native::session, port);
}

bool is_supported() noexcept {
    return pectin_display_supported(&native::session);
}

bool disable_port(uint32_t port, bool *began) noexcept {
    native::PortIo io(port);
    return pectin_display_stop(&native::session, port, io.get(), began);
}

bool set_mode(uint32_t port, const mbox::EdidTiming &timing, uint64_t address,
              uint32_t stride, uint32_t slot, bool hdmi, bool scdc, ModeSetResult &out,
              Notification (*before_program)() noexcept) noexcept {
    native::PortIo io(port);
    BootTarget target{{}, address, stride, slot, hdmi, scdc};
    display_link::Request request{&timing, &target, io.get(), &out};
    return pectin_display_program(&native::session, port, &request, nullptr, before_program);
}

bool set_boot_pair(uint32_t primary, const BootTarget (&targets)[2],
                   ModeSetResult (&results)[2]) noexcept {
    native::PortIo first(primary), second(primary ^ 1u);
    BootTarget stable[2]{};
    display_link::Request requests[2]{};
    for (unsigned i = 0; i < 2; ++i) {
        const auto& t = targets[i];
        stable[i] = {{}, t.address, t.stride, t.slot, t.hdmi, t.scdc};
        requests[i] = {&t.timing, &stable[i], i ? second.get() : first.get(), &results[i]};
    }
    return pectin_display_program(&native::session, primary, &requests[0], &requests[1], nullptr);
}

} // namespace pectin::hdmi_kms
