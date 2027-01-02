// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IoPages;
namespace hdmi_kms { struct ModeSetResult; struct BootTarget; struct Notification; }
namespace mbox { struct EdidTiming; }
namespace mbox::property { struct Channel; }

// The session retains the validated images across the native notification.
namespace raster_counts {
struct Words { uint32_t first, second, third, fourth; };
} // namespace raster_counts

namespace timing_program {
struct Image {
    uint32_t x1, x2, y1, y2, y2alt;
    raster_counts::Words counts;
};
static_assert(sizeof(Image) == 36 && alignof(Image) == 4);
static_assert(offsetof(Image, y2alt) == 16 && offsetof(Image, counts) == 20);
} // namespace timing_program

namespace link_synthesis {
struct Plan {
    uint32_t first, last, divider;
    uint64_t nominal;
    uint32_t count, divider_word, count_word, word_mode, profile;
};
static_assert(sizeof(Plan) == 48 && alignof(Plan) == 8);
static_assert(offsetof(Plan, divider) == 8 && offsetof(Plan, nominal) == 16);
static_assert(offsetof(Plan, count) == 24 && offsetof(Plan, divider_word) == 28);
static_assert(offsetof(Plan, count_word) == 32 && offsetof(Plan, word_mode) == 36 &&
              offsetof(Plan, profile) == 40);
} // namespace link_synthesis

namespace avi_image {
struct Image { uint32_t words[9]; };
static_assert(sizeof(Image) == 36 && alignof(Image) == 4);
} // namespace avi_image

namespace hvs_layout { struct Channel; }

namespace plane_program {
struct Image {
    uint32_t words[10];
    uint32_t control;
};
static_assert(sizeof(Image) == 44 && alignof(Image) == 4 && offsetof(Image, control) == 40);
} // namespace plane_program

namespace display_link {
struct Rates {
    uint32_t first, second, third;
};
struct SinkState {
    bool pending, clear, completed;
};
static_assert(sizeof(SinkState) == 3 && alignof(SinkState) == 1);
static_assert(offsetof(SinkState, clear) == 1 && offsetof(SinkState, completed) == 2);
struct Window {
    void *region;
    uint64_t base;
    uint32_t bytes;
};
struct Apertures {
    Window shared[3], ports[2][7];
    bool (*valid)(const void *) noexcept;
    bool (*map)(void *, const IoPages *, uint32_t) noexcept;
    uint32_t (*chip_id)() noexcept;
    bool (*enabled)() noexcept;
};
static_assert(sizeof(Window) == 24 && alignof(Window) == 8);
static_assert(offsetof(Window, region) == 0 && offsetof(Window, base) == 8 && offsetof(Window, bytes) == 16);
static_assert(sizeof(Apertures) == 440 && alignof(Apertures) == 8);
static_assert(offsetof(Apertures, shared) == 0 && offsetof(Apertures, ports) == 72);
static_assert(offsetof(Apertures, valid) == 408 && offsetof(Apertures, map) == 416);
static_assert(offsetof(Apertures, chip_id) == 424 && offsetof(Apertures, enabled) == 432);
struct Phy {
    const void *phy, *rate, *hdmi, *dvp, *valve, *csc, *video, *packet, *hvs, *controller;
    bool (*valid)(const void *) noexcept;
    void (*write)(const void *, uint32_t offset, uint32_t value) noexcept;
    bool (*read)(const void *, uint32_t offset, uint32_t *value) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*unconfirmed_hdr)(uint32_t port) noexcept;
    void (*dsb_sy)() noexcept;
    uint64_t ddc_base;
    void *ddc;
    bool (*map_ddc)(uint32_t port, const IoPages *, void *) noexcept;
    uint64_t (*now_usec)() noexcept;
    void (*report)(uint32_t port, const mbox::EdidTiming*, uint8_t chip,
                   const hdmi_kms::ModeSetResult*, bool high, bool acknowledged) noexcept;
};
struct Port {
    uint32_t rate;
    SinkState sink;
    bool firmware;
};
struct Engine {
    Port ports[2];
    uint8_t setup, chip;
    bool ready[2];
};
struct Values {
    timing_program::Image image;
    avi_image::Image frame;
    link_synthesis::Plan plan;
    plane_program::Image plane;
    uint32_t slot;
    bool high;
};
struct Draft {
    const mbox::EdidTiming *timing;
    hdmi_kms::BootTarget *target;
    Values *values;
    hdmi_kms::ModeSetResult *result;
};
static_assert(sizeof(Draft) == 32 && alignof(Draft) == 8);
static_assert(offsetof(Draft, timing) == 0 && offsetof(Draft, target) == 8);
static_assert(offsetof(Draft, values) == 16 && offsetof(Draft, result) == 24);
struct Output {
    const Phy *io;
    const hdmi_kms::BootTarget *target;
    const Values *values;
    hdmi_kms::ModeSetResult *result;
};

static_assert(sizeof(Port) == 8 && alignof(Port) == 4);
static_assert(offsetof(Port, rate) == 0 && offsetof(Port, sink) == 4 && offsetof(Port, firmware) == 7);
static_assert(sizeof(Engine) == 20 && alignof(Engine) == 4);
static_assert(offsetof(Engine, ports) == 0 && offsetof(Engine, setup) == 16 && offsetof(Engine, chip) == 17);
static_assert(offsetof(Engine, ready) == 18);
static_assert(sizeof(Output) == 32 && alignof(Output) == 8);
static_assert(offsetof(Output, io) == 0 && offsetof(Output, target) == 8);
static_assert(offsetof(Output, values) == 16 && offsetof(Output, result) == 24);
static_assert(sizeof(Phy) == 176 && alignof(Phy) == 8);
static_assert(offsetof(Phy, phy) == 0 && offsetof(Phy, rate) == 8);
static_assert(offsetof(Phy, hdmi) == 16 && offsetof(Phy, dvp) == 24);
static_assert(offsetof(Phy, valve) == 32 && offsetof(Phy, csc) == 40);
static_assert(offsetof(Phy, video) == 48 && offsetof(Phy, packet) == 56);
static_assert(offsetof(Phy, hvs) == 64 && offsetof(Phy, controller) == 72);
static_assert(offsetof(Phy, valid) == 80);
static_assert(offsetof(Phy, write) == 88 && offsetof(Phy, read) == 96);
static_assert(offsetof(Phy, delay_us) == 104 && offsetof(Phy, sleep_ms) == 112);
static_assert(offsetof(Phy, unconfirmed_hdr) == 120 && offsetof(Phy, dsb_sy) == 128);
static_assert(offsetof(Phy, ddc_base) == 136 && offsetof(Phy, ddc) == 144);
static_assert(offsetof(Phy, map_ddc) == 152 && offsetof(Phy, now_usec) == 160);
static_assert(offsetof(Phy, report) == 168);
static_assert(sizeof(Rates) == 12 && alignof(Rates) == 4);
static_assert(offsetof(Rates, second) == 4 && offsetof(Rates, third) == 8);
} // namespace display_link

extern "C" {
bool pectin_display_permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept;
void pectin_display_channel(bool later, uint32_t index, hvs_layout::Channel*) noexcept;
// A missing lock passes a null engine to clear the reports without touching
// hardware. A zero first rate rejects the mode before notification.
display_link::Rates pectin_display_prepare(display_link::Engine*, const display_link::Apertures*,
                                           const mbox::property::Channel*, uint32_t primary,
                                           display_link::Draft*, display_link::Draft*) noexcept;
// Borrow the initialized engine exclusively while holding the shared HDMI
// lock. Both inactive HVS lists remain separate from every active list.
// A null port requests just the silicon query and shared windows.
bool pectin_display_acquire(display_link::Engine*, const display_link::Apertures*, const uint32_t *port) noexcept;
bool pectin_display_stop(display_link::Engine*, const display_link::Phy*, uint32_t port) noexcept;
bool pectin_display_drive(display_link::Engine*, uint32_t primary, const mbox::property::Channel*,
                          display_link::Rates, display_link::Output*, display_link::Output*,
                          const hdmi_kms::Notification*) noexcept;
}
} // namespace pectin
