// SPDX-License-Identifier: MIT
#pragma once

// The caller holds the HDMI lock and keeps the selected display list inactive.
#include "io_sync.hpp"
#include "board_mode.hpp"
#include "descriptor_setup.hpp"
#include "level_cycle.hpp"
#include "word_access.hpp"

namespace pectin::hdmi_kms::native {

[[nodiscard]] static bool stop_output(uint32_t port) noexcept {
    if (!state.regions.ready(port)) return false;
    const bool stopped = run_phy(port, nullptr);
    (void)state.sinks[port].retire(mbox::scdc_write, kpi_IOSleep);
    if (stopped) {
        state.rate[port] = 0;
        state.firmware[port] = false;
    }
    return stopped;
}

template<bool Later>
static constexpr auto scaler_setup = [] {
    constexpr auto& setup = hvs_layout::setup;
    constexpr auto priority = scanout_image::priority_offset(Later);
    return descriptor_setup::Configuration<5>{
        bcm2712_resources::hvs.size,
        {scanout_image::global_offset, 1u << 31, setup.global},
        {{priority, setup.priority_0},
         {priority + 4, setup.priority_1},
         {hvs_layout::buffer_offsets[Later][2], setup.composite_buffer_2},
         {hvs_layout::buffer_offsets[Later][1], setup.composite_buffer_1},
         {hvs_layout::buffer_offsets[Later][0], setup.composite_buffer_0}}
    };
}();

[[nodiscard]] static bool select_plane(uint32_t port, const board_mode::Values& values,
                                        ModeSetResult& out) noexcept {
    const auto& hvs = state.regions.shared().hvs;
    const auto& channel = values.channel;
    const descriptor_setup::Target target{port, bcm2712_resources::hvs.size,
        scanout_image::list_base_bytes, scanout_image::capacity, values.slot, channel.head};
    const auto& words = values.plane.words;
    if (!descriptor_setup::valid(target, sizeof(words) / sizeof(words[0]))) return false;
    const bool ready = state.chip == 0x54 ? state.setup.apply<scaler_setup<true>>(hvs)
                                          : state.setup.apply<scaler_setup<false>>(hvs);
    if (!ready || descriptor_setup::publish(hvs, target, words, out.hvs_primary, platform::dsb_sy)
                  != descriptor_setup::Status::ok) return false;

    hvs.wr32(channel.control0, 1u << 30);
    if (!operations::replace_word(hvs, channel.control1, 0x101, 0x100)) return false;
    hvs.wr32(channel.control0, values.plane.control);
    return true;
}

static void start_output(uint32_t port, const mbox::EdidTiming& t, bool hdmi,
                         const board_mode::Values& values, ModeSetResult& out) noexcept {
    if (!state.regions.ready(port)) return;
    // Once programming starts, only a confirmed stop can drop this demand.
    state.rate[port] = t.link_hz();
    const auto& shared = state.regions.shared();
    const auto& local = state.regions.local(port);
    const auto& controller = shared.dvp_controller;
    const auto& resource = port ? bcm2712_resources::hdmi1 : bcm2712_resources::hdmi0;
    if (!operations::replace_word(controller, 8, 1u << (3 + port), 0) ||
        !level_cycle(controller, 4, resource.reset_selector, ActiveLevel::high, 10, udelay)) return;
    udelay(10);
    shared.hd.wr32(0, 0);
    if (!operations::replace_word(local.dvp, 0xbc, 2, 2) || !select_plane(port, values, out)) return;

    SinkPhase before{};
    if (values.high) {
        // A live retry is still required regardless of this initial ACK.
        before = state.sinks[port].prepare(t.link_hz(), values.high, mbox::scdc_write, kpi_IOSleep);
        if (!operations::replace_word(local.hdmi, 0x1e4, 1, 1)) return;
    }
    out.vco_div = values.plan.divider;
    out.rm_offset = values.plan.count;
    const auto raster = calc::raster_input(t);
    display_link::Start start{&values.plan, &values.image, &values.frame, &out.waits,
                              hdmi, raster.hpositive, raster.vpositive, t.hdr_peak};
    if (!run_phy(port, &start)) return;

    const auto after = state.sinks[port].live(mbox::scdc_write, kpi_IOSleep);
    const bool acknowledged = before.success || after.success;
    out.pclk_hz = t.pclk_hz;
    out.hvs_d0 = state.chip == 0x54;
    out.hvs_ctrl0 = shared.hvs.rd32(values.channel.control0);
    out.ok = display_guard::confirmed(true, values.high, acknowledged);
    klog("[pectin:kms] port %u %ux%u %u mHz pixel %u kHz chip %02x div %u mult %u "
         "SCDC required %u accepted %u ctrl0 %08x hdr %u\n",
         port, t.width, t.height, t.refresh_mhz, t.pclk_hz / 1000, state.chip,
         out.vco_div, out.rm_offset, values.high, acknowledged, out.hvs_ctrl0,
         unsigned(t.hdr_peak));
}

} // namespace pectin::hdmi_kms::native
