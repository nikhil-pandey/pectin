// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IoPages;
namespace hdmi_kms { struct ModeSetResult; struct BootTarget; }
namespace board_mode { struct Values; }
namespace mbox { struct EdidTiming; }
namespace mbox::property { struct Channel; }

// Timing and register images borrowed by the mode setter. The native owner
// stages these together and publishes them only after all builders succeed.
namespace raster_counts {
struct Words { uint32_t first, second, third, fourth; };
} // namespace raster_counts

namespace timing_program {
struct Axis {
    uint16_t active, blanking, front, sync;
};
struct Request {
    Axis h, v;
    bool hpositive, vpositive;
    uint32_t hz;
};
struct Image {
    uint32_t x1, x2, y1, y2, y2alt;
    raster_counts::Words counts;
};
static_assert(sizeof(Axis) == 8 && alignof(Axis) == 2);
static_assert(offsetof(Axis, blanking) == 2 && offsetof(Axis, front) == 4 && offsetof(Axis, sync) == 6);
static_assert(sizeof(Request) == 24 && alignof(Request) == 4);
static_assert(offsetof(Request, v) == 8 && offsetof(Request, hpositive) == 16);
static_assert(offsetof(Request, vpositive) == 17 && offsetof(Request, hz) == 20);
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
struct PlaneRequest {
    uint64_t address;
    uint32_t width, height, stride, context, port;
    bool later, ten_bits;
};
struct Storage {
    uint64_t address;
    uint32_t stride, slot;
    uint16_t height;
};
enum class ClockPeer : uint8_t { untracked = 0, native = 1, firmware = 2, paired = 3 };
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
};
static_assert(sizeof(Window) == 24 && alignof(Window) == 8);
static_assert(offsetof(Window, region) == 0 && offsetof(Window, base) == 8 && offsetof(Window, bytes) == 16);
static_assert(sizeof(Apertures) == 432 && alignof(Apertures) == 8);
static_assert(offsetof(Apertures, shared) == 0 && offsetof(Apertures, ports) == 72);
static_assert(offsetof(Apertures, valid) == 408 && offsetof(Apertures, map) == 416);
static_assert(offsetof(Apertures, chip_id) == 424);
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
struct Output {
    const Phy *io;
    const hdmi_kms::BootTarget *target;
    const board_mode::Values *values;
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
static_assert(sizeof(PlaneRequest) == 32 && alignof(PlaneRequest) == 8);
static_assert(offsetof(PlaneRequest, width) == 8 && offsetof(PlaneRequest, height) == 12);
static_assert(offsetof(PlaneRequest, stride) == 16 && offsetof(PlaneRequest, context) == 20);
static_assert(offsetof(PlaneRequest, port) == 24 && offsetof(PlaneRequest, later) == 28 &&
              offsetof(PlaneRequest, ten_bits) == 29);
static_assert(sizeof(Storage) == 24 && alignof(Storage) == 8);
static_assert(offsetof(Storage, stride) == 8 && offsetof(Storage, slot) == 12 && offsetof(Storage, height) == 16);
static_assert(sizeof(Rates) == 12 && alignof(Rates) == 4);
static_assert(offsetof(Rates, second) == 4 && offsetof(Rates, third) == 8);
} // namespace display_link

// All requests and images are borrowed synchronously. Failed builders leave
// the destination unchanged. The clock planner signals failure via divider 0.
extern "C" {
uint32_t pectin_display_classify(uint64_t hz) noexcept;
bool pectin_display_permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept;
void pectin_display_make_plan(uint32_t hz, link_synthesis::Plan*) noexcept;
// Borrow the initialized engine exclusively while holding the shared HDMI
// lock. Both inactive HVS lists remain separate from every active list.
// A null port requests just the silicon query and shared windows.
bool pectin_display_acquire(display_link::Engine*, const display_link::Apertures*, const uint32_t *port) noexcept;
bool pectin_display_stop(display_link::Engine*, const display_link::Phy*, uint32_t port) noexcept;
bool pectin_display_drive(display_link::Engine*, uint32_t primary, const mbox::property::Channel*,
                          display_link::Rates, display_link::Output*, display_link::Output*) noexcept;
bool pectin_display_raster(const timing_program::Request*, uint64_t address, uint32_t stride,
                           timing_program::Image*) noexcept;
bool pectin_display_avi(uint16_t width, uint16_t height, uint8_t vic, bool hdr, avi_image::Image*) noexcept;
void pectin_display_channel(bool later, uint32_t index, hvs_layout::Channel*) noexcept;
bool pectin_display_plane(const display_link::PlaneRequest*, plane_program::Image*) noexcept;
bool pectin_display_storage_fits(display_link::Storage) noexcept;
bool pectin_display_separate(display_link::Storage, display_link::Storage) noexcept;
// A zero first rate rejects preparation. Keep the HDMI lock across the
// stop and apply stages. Each request separately acquires the mailbox lock.
display_link::Rates pectin_display_prepare_clocks(const mbox::property::Channel*, uint32_t target,
                                                   display_link::ClockPeer peer, uint32_t peer_hz) noexcept;
}
} // namespace pectin
