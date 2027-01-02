// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "vc_mailbox.hpp"

namespace pectin { struct IoPages; }
namespace pectin::display::hdr {
extern "C" uint32_t pectin_display_hdr_nits(uint8_t) noexcept;
}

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

/* One 32-byte DDC read of EDID offset 0 on HDMI port 0/1 (monitor presence probe, no retries).
 * kEdid: the EDID block-0 header answered; kNoAnswer: NAK/timeout (out_st = BSC IIC_EN status). */
enum class DdcProbe : uint8_t { kNoAnswer, kEdid, kNotEdid, kUnavailable };
static_assert(sizeof(DdcProbe) == 1 && alignof(DdcProbe) == 1);
static_assert(uint8_t(DdcProbe::kNoAnswer) == 0 && uint8_t(DdcProbe::kEdid) == 1);
static_assert(uint8_t(DdcProbe::kNotEdid) == 2 && uint8_t(DdcProbe::kUnavailable) == 3);

struct DdcFailure {
    uint32_t control, format, enable, status;
    uint8_t header[8];
    bool read, changed;
};

struct Ddc {
    bool (*snapshot)(uint32_t port, const IoPages *, IoMapping *) noexcept;
    uint64_t (*now)();
    void (*delay)(uint32_t us);
    void (*sleep)(uint32_t ms);
    void (*unstable)(uint32_t port, uint32_t attempt, bool changed) noexcept;
    void (*recovered)(uint32_t port, uint32_t attempt, uint32_t limit, uint32_t bytes, uint64_t ms) noexcept;
    void (*failed)(uint32_t port, uint32_t attempts, uint32_t limit, uint64_t ms, const DdcFailure *) noexcept;
    uint8_t *(*cache)(uint32_t port, const uint8_t *base, const uint8_t *extension) noexcept;
    void (*report)(uint32_t port, uint32_t index, uint8_t kind, uint32_t status) noexcept;
};
extern const Ddc ddc;

static_assert(sizeof(DdcFailure) == 28 && alignof(DdcFailure) == 4);
static_assert(offsetof(DdcFailure, control) == 0 && offsetof(DdcFailure, format) == 4);
static_assert(offsetof(DdcFailure, enable) == 8 && offsetof(DdcFailure, status) == 12);
static_assert(offsetof(DdcFailure, header) == 16 && offsetof(DdcFailure, read) == 24);
static_assert(offsetof(DdcFailure, changed) == 25);
static_assert(sizeof(Ddc) == 72 && alignof(Ddc) == 8);
static_assert(offsetof(Ddc, snapshot) == 0 && offsetof(Ddc, now) == 8);
static_assert(offsetof(Ddc, delay) == 16 && offsetof(Ddc, sleep) == 24);
static_assert(offsetof(Ddc, unstable) == 32 && offsetof(Ddc, recovered) == 40);
static_assert(offsetof(Ddc, failed) == 48 && offsetof(Ddc, cache) == 56);
static_assert(offsetof(Ddc, report) == 64);

enum class EdidSource : uint32_t { none = 0, ddc = 1, mailbox = 2 };
struct BootEdid {
    uint32_t port, attempts;
    EdidSource source;
};
static_assert(sizeof(BootEdid) == 12 && alignof(BootEdid) == 4);
static_assert(offsetof(BootEdid, port) == 0 && offsetof(BootEdid, attempts) == 4 && offsetof(BootEdid, source) == 8);

extern "C" {
DdcProbe pectin_display_read_ddc(const Ddc *, uint32_t port, uint8_t *, uint32_t *) noexcept;
BootEdid pectin_display_boot_edid(const Ddc *, const property::Channel *, int32_t connector,
                                  uint8_t raw[256], uint32_t *length, EdidMode *) noexcept;
bool pectin_display_discover(const Ddc *, uint32_t port, uint8_t raw[256], uint32_t *length,
                             EdidMode *, bool stand_in = false) noexcept;
}
} // namespace pectin::mbox
