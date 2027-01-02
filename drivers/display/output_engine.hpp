// SPDX-License-Identifier: MIT
#pragma once

// The caller holds the HDMI lock and keeps the selected display list inactive.
#include "io_sync.hpp"
#include "board_mode.hpp"

namespace pectin::hdmi_kms::native {

[[nodiscard]] static bool stop_output(uint32_t port) noexcept {
    if (!state.regions.ready(port)) return false;
    const auto io = port_io(port);
    const bool stopped = pectin_display_phy(&io, port, state.chip == 0x54, nullptr);
    (void)state.sinks[port].retire(mbox::scdc_write, kpi_IOSleep);
    if (stopped) {
        state.rate[port] = 0;
        state.firmware[port] = false;
    }
    return stopped;
}

static void start_output(uint32_t port, const mbox::EdidTiming& t, bool hdmi,
                         const board_mode::Values& values, ModeSetResult& out) noexcept {
    if (!state.regions.ready(port)) return;
    // Once programming starts, only a confirmed stop can drop this demand.
    state.rate[port] = t.link_hz();
    const auto io = port_io(port);
    const bool later = state.chip == 0x54;
    if (!pectin_display_select_plane(&io, port, later, &state.setup, values.slot, &values.plane,
                               &out.hvs_primary)) return;

    SinkPhase before{};
    if (values.high) {
        // A live retry is still required regardless of this initial ACK.
        before = state.sinks[port].prepare(t.link_hz(), values.high, mbox::scdc_write, kpi_IOSleep);
    }
    const auto raster = calc::raster_input(t);
    display_link::Start start{&values.plan, &values.image, &values.frame, &out,
                              hdmi, raster.hpositive, raster.vpositive, t.hdr_peak, values.high};
    if (!pectin_display_phy(&io, port, later, &start)) return;

    const auto after = state.sinks[port].live(mbox::scdc_write, kpi_IOSleep);
    const bool acknowledged = before.success || after.success;
    out.pclk_hz = t.pclk_hz;
    out.hvs_d0 = later;
    out.hvs_ctrl0 = state.regions.shared().hvs.rd32(values.channel.control0);
    out.ok = display_guard::confirmed(true, values.high, acknowledged);
    klog("[pectin:kms] port %u %ux%u %u mHz pixel %u kHz chip %02x div %u mult %u "
         "SCDC required %u accepted %u ctrl0 %08x hdr %u\n",
         port, t.width, t.height, t.refresh_mhz, t.pclk_hz / 1000, state.chip,
         out.vco_div, out.rm_offset, values.high, acknowledged, out.hvs_ctrl0,
         unsigned(t.hdr_peak));
}

} // namespace pectin::hdmi_kms::native
