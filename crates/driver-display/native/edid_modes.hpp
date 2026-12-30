// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "edid.hpp"

namespace pectin::mbox {
static_assert(kEdidMaxTimings == 32 && kEdidFlagPreferred == 1 && kEdidFlagHasDtd == 2);
static_assert(kEdidFlagHPos == 4 && kEdidFlagVPos == 8);
static_assert(sizeof(EdidTiming) == 28 && alignof(EdidTiming) == 4);
static_assert(offsetof(EdidTiming, refresh_mhz) == 4 && offsetof(EdidTiming, h_blank) == 8);
static_assert(offsetof(EdidTiming, pclk_hz) == 20 && offsetof(EdidTiming, flags) == 24);
static_assert(offsetof(EdidTiming, vic) == 25 && offsetof(EdidTiming, preferred) == 26);
static_assert(offsetof(EdidTiming, hdr_peak) == 27);

static_assert(sizeof(display::hdr::Sink) == 7 && alignof(display::hdr::Sink) == 1);
static_assert(offsetof(display::hdr::Sink, peak) == 4 && offsetof(display::hdr::Sink, darkest) == 6);
static_assert(sizeof(EdidMode) == 1028 && alignof(EdidMode) == 4);
static_assert(offsetof(EdidMode, manufacturer) == 1 && offsetof(EdidMode, monitor_name) == 5);
static_assert(offsetof(EdidMode, serial_text) == 19 && offsetof(EdidMode, blocks) == 33);
static_assert(offsetof(EdidMode, features) == 34 && offsetof(EdidMode, native_w) == 36);
static_assert(offsetof(EdidMode, product_id) == 40 && offsetof(EdidMode, serial_number) == 44);
static_assert(offsetof(EdidMode, week_of_manufacture) == 48 && offsetof(EdidMode, year_of_manufacture) == 50);
static_assert(offsetof(EdidMode, width) == 52 && offsetof(EdidMode, refresh_mhz) == 60);
static_assert(offsetof(EdidMode, width_cm) == 64 && offsetof(EdidMode, interlaced) == 72);
static_assert(offsetof(EdidMode, min_vrefresh) == 73 && offsetof(EdidMode, max_hfreq_khz) == 76);
static_assert(offsetof(EdidMode, max_pclk_mhz) == 78 && offsetof(EdidMode, max_tmds_mhz) == 80);
static_assert(offsetof(EdidMode, is_hdmi) == 82 && offsetof(EdidMode, scdc_supported) == 83);
static_assert(offsetof(EdidMode, scan) == 84 && offsetof(EdidMode, hdr) == 87);
static_assert(offsetof(EdidMode, red_x) == 96 && offsetof(EdidMode, white_y) == 124);
static_assert(offsetof(EdidMode, timing_count) == 128 && offsetof(EdidMode, timings) == 132);

struct EdidPreference {
    uint32_t width, height, refresh_mhz;
    uint32_t width_mm, height_mm;
    uint32_t width_cm, height_cm;
};

static_assert(sizeof(EdidPreference) == 28 && alignof(EdidPreference) == 4);
static_assert(offsetof(EdidPreference, refresh_mhz) == 8 && offsetof(EdidPreference, width_mm) == 12);
static_assert(offsetof(EdidPreference, width_cm) == 20 && offsetof(EdidPreference, height_cm) == 24);

struct DdcFailure {
    uint32_t control, format, enable, status;
    uint8_t header[8];
    bool read, changed;
};

struct DdcDiscovery {
    const monitor_controller::Callbacks *ports[2];
    void (*sleep)(uint32_t ms) noexcept;
    void (*unstable)(uint32_t port, uint32_t attempt, bool changed) noexcept;
    void (*recovered)(uint32_t port, uint32_t attempt, uint32_t limit, uint32_t bytes, uint64_t ms) noexcept;
    void (*failed)(uint32_t port, uint32_t attempts, uint32_t limit, uint64_t ms, const DdcFailure *) noexcept;
};

static_assert(sizeof(DdcFailure) == 28 && alignof(DdcFailure) == 4);
static_assert(offsetof(DdcFailure, control) == 0 && offsetof(DdcFailure, format) == 4);
static_assert(offsetof(DdcFailure, enable) == 8 && offsetof(DdcFailure, status) == 12);
static_assert(offsetof(DdcFailure, header) == 16 && offsetof(DdcFailure, read) == 24);
static_assert(offsetof(DdcFailure, changed) == 25);
static_assert(sizeof(DdcDiscovery) == 48 && alignof(DdcDiscovery) == 8);
static_assert(offsetof(DdcDiscovery, ports) == 0 && offsetof(DdcDiscovery, sleep) == 16);
static_assert(offsetof(DdcDiscovery, unstable) == 24 && offsetof(DdcDiscovery, recovered) == 32);
static_assert(offsetof(DdcDiscovery, failed) == 40);

extern "C" {
bool pectin_display_discover(const DdcDiscovery *, uint8_t *, uint32_t *, uint32_t *, uint32_t *) noexcept;
void pectin_display_edid_more(const monitor_controller::Callbacks *, uint32_t port, uint32_t count,
                              uint8_t *cache, EdidMode *, void (*report)(uint32_t, uint32_t, uint8_t, uint32_t) noexcept) noexcept;
void pectin_display_cvt_rb(uint32_t, uint32_t, uint32_t, EdidTiming *) noexcept;
bool pectin_display_edid_base(const uint8_t *block, EdidMode *, EdidPreference *) noexcept;
void pectin_display_edid_extension(const uint8_t *block, EdidMode *, bool first) noexcept;
bool pectin_display_edid_finish(const uint8_t *base, EdidMode *, EdidPreference *) noexcept;
}
} // namespace pectin::mbox
