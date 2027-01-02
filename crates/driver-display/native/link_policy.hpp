// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IoPages;
namespace hdmi_kms { struct ModeSetResult; struct BootTarget; struct Notification; }
namespace hdmi_access { struct Mutex; }
namespace mbox { struct EdidTiming; }
namespace mbox::property { struct Channel; }

namespace hvs_layout { struct Channel; }

namespace plane_program {
struct Image {
    uint32_t words[10];
    uint32_t control;
};
static_assert(sizeof(Image) == 44 && alignof(Image) == 4 && offsetof(Image, control) == 40);
} // namespace plane_program

namespace display_link {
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
    int (*parse)(const char *, void *, int);
};
static_assert(sizeof(Window) == 24 && alignof(Window) == 8);
static_assert(offsetof(Window, region) == 0 && offsetof(Window, base) == 8 && offsetof(Window, bytes) == 16);
static_assert(sizeof(Apertures) == 440 && alignof(Apertures) == 8);
static_assert(offsetof(Apertures, shared) == 0 && offsetof(Apertures, ports) == 72);
static_assert(offsetof(Apertures, valid) == 408 && offsetof(Apertures, map) == 416);
static_assert(offsetof(Apertures, chip_id) == 424 && offsetof(Apertures, parse) == 432);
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
struct Device {
    Engine *engine;
    const Apertures *apertures;
    const hdmi_access::Mutex *mutex;
    const mbox::property::Channel *(*mailbox)() noexcept;
};
struct Request {
    const mbox::EdidTiming *timing;
    hdmi_kms::BootTarget *target;
    const Phy *io;
    hdmi_kms::ModeSetResult *result;
};
static_assert(sizeof(Device) == 32 && alignof(Device) == 8);
static_assert(offsetof(Device, engine) == 0 && offsetof(Device, apertures) == 8);
static_assert(offsetof(Device, mutex) == 16 && offsetof(Device, mailbox) == 24);
static_assert(sizeof(Request) == 32 && alignof(Request) == 8);
static_assert(offsetof(Request, timing) == 0 && offsetof(Request, target) == 8);
static_assert(offsetof(Request, io) == 16 && offsetof(Request, result) == 24);

static_assert(sizeof(Port) == 8 && alignof(Port) == 4);
static_assert(offsetof(Port, rate) == 0 && offsetof(Port, sink) == 4 && offsetof(Port, firmware) == 7);
static_assert(sizeof(Engine) == 20 && alignof(Engine) == 4);
static_assert(offsetof(Engine, ports) == 0 && offsetof(Engine, setup) == 16 && offsetof(Engine, chip) == 17);
static_assert(offsetof(Engine, ready) == 18);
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
} // namespace display_link

extern "C" {
bool pectin_display_permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept;
void pectin_display_channel(bool later, uint32_t index, hvs_layout::Channel*) noexcept;
// Each call enters the shared audio/display lock before accessing the engine.
// Request storage and controller scratch stay live through the notification.
bool pectin_display_supported(const display_link::Device*) noexcept;
void pectin_display_detached(const display_link::Device*, uint32_t port) noexcept;
bool pectin_display_stop(const display_link::Device*, uint32_t port,
                         const display_link::Phy*, bool *began) noexcept;
bool pectin_display_program(const display_link::Device*, uint32_t primary,
                            display_link::Request*, display_link::Request*,
                            hdmi_kms::Notification (*notify)() noexcept) noexcept;
}
} // namespace pectin
