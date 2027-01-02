#pragma once
/* BCM2712 VideoCore Property Mailbox driver (clocks, thermal, board info). */

#include <stddef.h>
#include <stdint.h>

#include "hdr.hpp"
#include "overscan.hpp"

namespace pectin::mbox {

/* Clock IDs defined by Raspberry Pi firmware Property Mailbox protocol */
inline constexpr uint32_t kClkV3d      = 5u;
inline constexpr uint32_t kClkM2mc     = 13u; /* HDMI HSM clock */
inline constexpr uint32_t kClkPixelBvb = 14u; /* HDMI Pixel BVB clock */
inline constexpr uint32_t kClkDisp     = 16u; /* HVS DISP clock */

struct Telemetry {
    uint32_t board_rev;
    uint32_t arm_cur_hz;
    uint32_t arm_meas_hz;
    uint32_t arm_max_hz;
    uint32_t v3d_cur_hz;
    uint32_t v3d_meas_hz;
    uint32_t v3d_max_hz;
    uint32_t temp_millic;
    uint32_t throttled;
};

static_assert(sizeof(Telemetry) == 36 && alignof(Telemetry) == 4);
static_assert(offsetof(Telemetry, board_rev) == 0 && offsetof(Telemetry, arm_cur_hz) == 4);
static_assert(offsetof(Telemetry, arm_meas_hz) == 8 && offsetof(Telemetry, arm_max_hz) == 12);
static_assert(offsetof(Telemetry, v3d_cur_hz) == 16 && offsetof(Telemetry, v3d_meas_hz) == 20);
static_assert(offsetof(Telemetry, v3d_max_hz) == 24 && offsetof(Telemetry, temp_millic) == 28);
static_assert(offsetof(Telemetry, throttled) == 32);

inline constexpr uint32_t kEdidMaxTimings = 32u;
inline constexpr uint8_t kEdidFlagPreferred = 1u << 0;
inline constexpr uint8_t kEdidFlagHasDtd    = 1u << 1;
inline constexpr uint8_t kEdidFlagHPos      = 1u << 2;
inline constexpr uint8_t kEdidFlagVPos      = 1u << 3;

struct EdidTiming {
    uint16_t width;
    uint16_t height;
    uint32_t refresh_mhz;
    uint16_t h_blank;
    uint16_t h_fp;
    uint16_t h_sw;
    uint16_t v_blank;
    uint16_t v_fp;
    uint16_t v_sw;
    uint32_t pclk_hz;
    uint8_t flags;
    uint8_t vic;
    bool preferred;
    uint8_t hdr_peak;             /* shown as HDR10 with this peak brightness (EDID code), 0: SDR */

    // Clock of the cable, in characters per second. Ten bits per color need a quarter more.
    constexpr uint32_t link_hz() const noexcept { return hdr_peak ? pclk_hz + pclk_hz / 4u : pclk_hz; }
};

struct EdidMode {
    bool valid;
    char manufacturer[4];
    char monitor_name[14];
    char serial_text[14];
    uint8_t blocks;               /* in pectin_display_full_edid(), zero if it holds nothing for this display */
    uint8_t features;             /* byte 24: power states and default color space */
    uint16_t native_w, native_h;  /* the panel, also when no mode of that size can be shown */
    uint16_t product_id;
    uint32_t serial_number;
    uint8_t week_of_manufacture;
    uint16_t year_of_manufacture;
    uint32_t width;
    uint32_t height;
    uint32_t refresh_mhz;
    uint32_t width_cm;
    uint32_t height_cm;
    bool interlaced;
    uint8_t min_vrefresh;
    uint8_t max_vrefresh;
    uint16_t max_hfreq_khz;
    uint16_t max_pclk_mhz;
    uint16_t max_tmds_mhz;
    bool is_hdmi;
    bool scdc_supported;
    display::overscan::Sink scan;
    display::hdr::Sink hdr;
    /* 16.16 fixed-point CIE 1931 chromaticity coordinates (0..65535) */
    uint32_t red_x, red_y;
    uint32_t green_x, green_y;
    uint32_t blue_x, blue_y;
    uint32_t white_x, white_y;
    uint32_t timing_count;
    EdidTiming timings[kEdidMaxTimings];
};

namespace property { struct Channel; }
extern "C" {
extern property::Channel pectin_mailbox_channel;
bool pectin_mailbox_prepare() noexcept;
bool pectin_mailbox_ready() noexcept;
bool pectin_mailbox_board_mac(uint8_t out_mac[6], uint32_t *tag_response) noexcept;
bool pectin_mailbox_set_state(uint32_t id, uint32_t state) noexcept;
// Switches the HEVC and ISP clocks on once, after device tree validation.
[[nodiscard]] bool pectin_mailbox_hevc_hold(uint32_t &version, volatile uint32_t *&mapping) noexcept;
bool pectin_mailbox_hevc_live() noexcept;
bool pectin_mailbox_hevc_owned() noexcept;
bool pectin_soc_temperature(uint32_t *out_millic) noexcept;
uint32_t pectin_restore_v3d_clock() noexcept;
void pectin_query_telemetry(Telemetry &out) noexcept;
void pectin_set_target_clocks(uint32_t arm_mhz, uint32_t v3d_mhz,
                              uint32_t *actual_arm_mhz, uint32_t *actual_v3d_mhz) noexcept;
}

}  // namespace pectin::mbox
