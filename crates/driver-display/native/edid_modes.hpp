// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox {
struct EdidTiming;

struct EdidPreference {
    uint32_t width, height, refresh_mhz;
    uint32_t width_mm, height_mm;
    uint32_t width_cm, height_cm;
};

struct EdidRange {
    uint16_t max_hfreq_khz, max_pclk_mhz, max_tmds_mhz;
    uint8_t max_vrefresh;
    bool scdc;
};

static_assert(sizeof(EdidPreference) == 28 && alignof(EdidPreference) == 4);
static_assert(offsetof(EdidPreference, refresh_mhz) == 8 && offsetof(EdidPreference, width_mm) == 12);
static_assert(offsetof(EdidPreference, width_cm) == 20 && offsetof(EdidPreference, height_cm) == 24);
static_assert(sizeof(EdidRange) == 8 && alignof(EdidRange) == 2);
static_assert(offsetof(EdidRange, max_pclk_mhz) == 2 && offsetof(EdidRange, max_tmds_mhz) == 4);
static_assert(offsetof(EdidRange, max_vrefresh) == 6 && offsetof(EdidRange, scdc) == 7);

extern "C" {
void pectin_display_cvt_rb(uint32_t, uint32_t, uint32_t, EdidTiming *) noexcept;
uint32_t pectin_display_edid_timing(EdidTiming *, uint32_t, const EdidTiming *, EdidPreference *,
                                    uint32_t, uint32_t) noexcept;
uint32_t pectin_display_edid_standard(EdidTiming *, uint32_t, uint32_t, uint32_t, uint32_t, bool) noexcept;
uint32_t pectin_display_edid_vic(EdidTiming *, uint32_t, uint8_t) noexcept;
uint32_t pectin_display_high_rates(EdidTiming *, uint32_t, EdidRange) noexcept;
bool pectin_display_preferred(EdidPreference *, const EdidTiming *) noexcept;
}
} // namespace pectin::mbox
