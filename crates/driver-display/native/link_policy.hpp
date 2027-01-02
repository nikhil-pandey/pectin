// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "vc_mailbox.hpp"

namespace pectin::hdmi_audio { struct Invalidation; }
namespace pectin::display { struct ScanoutStorage; }
namespace pectin::platform { struct StorageOps; }

namespace pectin::hdmi_kms {

// Borrow the selected output only after the mode request has been accepted.
// The native owners keep these records alive through the locked change.
struct Notification {
    const hdmi_audio::Invalidation *audio;
    const display::ScanoutStorage *storage;
    const platform::StorageOps *operations;
    const uint32_t *clear_bytes;
};
static_assert(sizeof(Notification) == 32 && alignof(Notification) == 8);
static_assert(offsetof(Notification, audio) == 0 && offsetof(Notification, storage) == 8);
static_assert(offsetof(Notification, operations) == 16 && offsetof(Notification, clear_bytes) == 24);

// A checked bit records a sampled wait, an expired bit records no match.
// Neither indicates whether a physical transition occurred.
struct ModeWaits {
    enum Check : uint8_t {
        valve_stop = 1u, scheduler = 2u, avi_idle = 4u, avi_active = 8u, alignment = 16u
    };
    uint8_t checked;
    uint8_t expired;
};

struct ModeSetResult {
    bool ok;  // All required startup checks matched. Never a scanout release fence.
    bool hvs_d0;
    ModeWaits waits;
    uint32_t vco_div;
    uint32_t rm_offset;
    uint32_t pclk_hz;
    uint32_t hvs_ctrl0;
    uint32_t hvs_primary[8];
};

struct BootTarget {
    mbox::EdidTiming timing;
    uint64_t address;
    uint32_t stride, slot;
    bool hdmi, scdc;
};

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
} // namespace pectin::hdmi_kms

namespace pectin {
struct IoMapping;
struct IoPages;
namespace hdmi_access { struct Mutex; }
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
    IoMapping *region;
    uint64_t base;
    uint32_t bytes;
};
struct Apertures {
    Window shared[3], ports[2][7];
    uintptr_t (*map_pages)(uint64_t, uint64_t);
    int (*parse)(const char *, void *, int);
};
static_assert(sizeof(Window) == 24 && alignof(Window) == 8);
static_assert(offsetof(Window, region) == 0 && offsetof(Window, base) == 8 && offsetof(Window, bytes) == 16);
static_assert(sizeof(Apertures) == 424 && alignof(Apertures) == 8);
static_assert(offsetof(Apertures, shared) == 0 && offsetof(Apertures, ports) == 72);
static_assert(offsetof(Apertures, map_pages) == 408 && offsetof(Apertures, parse) == 416);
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
    void (*delay_us)(uint32_t);
    void (*sleep_ms)(uint32_t);
    uint64_t (*now_usec)();
    uint64_t ddc_bases[2];
    bool (*map_ddc)(uint32_t port, const IoPages *, IoMapping *) noexcept;
    void (*unconfirmed_hdr)(uint32_t port) noexcept;
    void (*report)(uint32_t port, const mbox::EdidTiming*, uint8_t chip,
                   const hdmi_kms::ModeSetResult*, bool high, bool acknowledged) noexcept;
};
struct Request {
    const mbox::EdidTiming *timing;
    hdmi_kms::BootTarget *target;
    hdmi_kms::ModeSetResult *result;
};
static_assert(sizeof(Device) == 96 && alignof(Device) == 8);
static_assert(offsetof(Device, engine) == 0 && offsetof(Device, apertures) == 8);
static_assert(offsetof(Device, mutex) == 16 && offsetof(Device, mailbox) == 24);
static_assert(offsetof(Device, delay_us) == 32 && offsetof(Device, sleep_ms) == 40);
static_assert(offsetof(Device, now_usec) == 48 && offsetof(Device, ddc_bases) == 56);
static_assert(offsetof(Device, map_ddc) == 72 && offsetof(Device, unconfirmed_hdr) == 80);
static_assert(offsetof(Device, report) == 88);
static_assert(sizeof(Request) == 24 && alignof(Request) == 8);
static_assert(offsetof(Request, timing) == 0 && offsetof(Request, target) == 8);
static_assert(offsetof(Request, result) == 16);

static_assert(sizeof(Port) == 8 && alignof(Port) == 4);
static_assert(offsetof(Port, rate) == 0 && offsetof(Port, sink) == 4 && offsetof(Port, firmware) == 7);
static_assert(sizeof(Engine) == 20 && alignof(Engine) == 4);
static_assert(offsetof(Engine, ports) == 0 && offsetof(Engine, setup) == 16 && offsetof(Engine, chip) == 17);
static_assert(offsetof(Engine, ready) == 18);
} // namespace display_link

extern "C" {
bool pectin_display_permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept;
void pectin_display_channel(bool later, uint32_t index, hvs_layout::Channel*) noexcept;
// Each call enters the shared audio/display lock before accessing the engine.
// Request storage and controller scratch stay live through the notification.
bool pectin_display_supported(const display_link::Device*) noexcept;
void pectin_display_detached(const display_link::Device*, uint32_t port) noexcept;
bool pectin_display_stop(const display_link::Device*, uint32_t port,
                         bool *began) noexcept;
// False means no shutdown began. A true return requires checking each
// result's ok flag before publishing. On failure keep both old and candidate
// storage pinned since the display list may already be armed. A pair is
// restricted to serialized boot with the primary caller first. A single
// notification runs once after validation and before the first stop.
bool pectin_display_program(const display_link::Device*, uint32_t primary,
                            display_link::Request*, display_link::Request*,
                            const hdmi_kms::Notification *notify) noexcept;
}
} // namespace pectin
