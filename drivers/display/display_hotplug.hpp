#pragma once
/* HDMI monitor presence tracking and IOMobileFramebuffer hot-plug notification bookkeeping for the
 * Raspberry Pi 5 display driver (display_bcm2712.cpp). Rust tracks the monitor and plans
 * notification changes. This adapter keeps the native port rights and async references.
 *
 * Presence: the display driver polls the HDMI DDC bus (I2C address 0x50) of both HDMI ports. A
 * monitor that is attached and powered answers with the EDID block-0 header. HPD is not used: the
 * HDMI_HOTPLUG level register sits in the HDMI core block, which is not clocked when the firmware
 * found no display at boot, and an LT6911UXC receiver keeps HPD high while its DDC is
 * not answering, so HPD alone would report a monitor that cannot be driven.
 *
 * Notifications: IOMobileFramebuffer.framework registers, per notification type, a port with
 * IOConnectSetNotificationPort (-> IOUserClient::registerNotificationPort) and then a callout with
 * external method 72 SetNotify {callback, refcon, type, tag mask}. A hot-plug event is delivered
 * as an async result with two 32-bit arguments (state low/high), like
 * IOMobileFramebufferLegacy::hotPlug_notify does (macOS 27.2.1 26B131). */

#include <stdint.h>

#include "../../crates/driver-display/native/monitor.hpp"

namespace pectin::display::hotplug {

// GET_DISPLAY_ID returns the firmware output ID. Firmware display indices
// are compacted, so index zero can represent either HDMI connector.
inline int hdmi_port_for_display_id(uint32_t id) noexcept {
    return pectin_display_port(id);
}

/* --------------------------------------------------------------------------------------------
 * Monitor identity: HDMI port and EDID bytes 8..17 (manufacturer, product, serial, week, year).
 * ------------------------------------------------------------------------------------------ */

inline EdidId edid_id_from(const uint8_t *edid32, uint32_t port) noexcept {
    return pectin_display_identity(edid32, port);
}

/* --------------------------------------------------------------------------------------------
 * Presence state machine. One probe per poll; the caller acts on the returned event and reports
 * the outcome back (connected / scanout_failed).
 * ------------------------------------------------------------------------------------------ */
enum class State : uint8_t {
    kAbsent,       /* nothing answers on DDC, macOS was told: no display */
    kNoScanout,    /* a monitor answers, but the firmware gave no framebuffer yet: no display */
    kConnected,    /* scanout running, macOS was told: display connected */
};

// pi5_hotplug=0 disables detection and 2 forces the initial report for diagnostics.
// In normal operation a RAM console alone does not count as an HDMI display.
inline bool connected_at_boot(bool scanout_up, uint32_t hotplug_mode) noexcept {
    return pectin_display_connected_at_boot(scanout_up, hotplug_mode);
}

enum class Event : uint8_t {
    kNone,
    kConnect,      /* monitor confirmed: read its EDID, bring up scanout, then connected()/scanout_failed() */
    kRetry,        /* kNoScanout: time to ask the firmware for a framebuffer again */
    kChanged,      /* another monitor (other EDID identity), or the first EDID of a display the
                      firmware drove without one: re-read EDID, reconfigure if needed */
    kDisconnect,   /* the monitor stopped answering: tell macOS */
};

inline const char *event_name(Event e) noexcept {
    switch (e) {
        case Event::kNone:       return "none";
        case Event::kConnect:    return "connect";
        case Event::kRetry:      return "retry";
        case Event::kChanged:    return "changed";
        case Event::kDisconnect: return "disconnect";
    }
    return "?";
}

struct Monitor {
    /* Three missed polls (2 s apart) before a connected monitor counts as removed: a single NAK
     * (bus noise, monitor busy) must not take the desktop away. */
    static constexpr uint32_t kRemoveConfirm = 3u;
    static constexpr uint32_t kRetryScanoutMs = 5000u;

    State state = State::kAbsent;
    /* The connection was seen on DDC. A display that the firmware drives without a readable
     * EDID (monitor without DDC, or DDC failing at boot) is never reported removed because DDC
     * is silent: presence on DDC was never the reason it counted as connected. */
    bool ddc_seen = false;
    EdidId id{};          /* identity of the connected (or kNoScanout) monitor */
    EdidId pending{};     /* identity seen by the last answering probe(s) */
    uint32_t ok_streak = 0u;
    uint32_t fail_streak = 0u;
    uint32_t since_retry_ms = 0u;

    /* Boot state as register_display() left it. */
    void boot(bool scanout_up, bool edid_read, const EdidId &boot_id) noexcept {
        pectin_display_boot(this, scanout_up, edid_read, boot_id);
    }

    /* One DDC probe result. `answered` = EDID header read; `seen` = its identity. */
    Event on_probe(bool answered, const EdidId &seen, uint32_t elapsed_ms) noexcept {
        return pectin_display_probe(this, answered, seen, elapsed_ms);
    }

    // A confirmed presence probe does not supply a complete EDID. Keep the
    // running firmware display and the normal removal debounce. Require a
    // new pair of presence probes before trying the full read again.
    void first_edid_failed() noexcept {
        pectin_display_first_edid_failed(this);
    }

    bool stand_in() const noexcept { return pectin_display_schedule(this).stand_in; }

    /* Scanout is up for the monitor `now_id` and macOS was told so. */
    void connected(const EdidId &now_id) noexcept {
        pectin_display_report(this, State::kConnected, now_id);
    }

    /* EDID read or firmware framebuffer failed: keep polling, retry the framebuffer later. */
    void scanout_failed(const EdidId &now_id) noexcept {
        pectin_display_report(this, State::kNoScanout, now_id);
    }

    /* The monitor was swapped (kChanged) and macOS was told it is gone before reconfiguring. */
    void disconnected() noexcept {
        pectin_display_report(this, State::kAbsent, {});
    }
};

/* --------------------------------------------------------------------------------------------
 * Scanout mode selection.
 * ------------------------------------------------------------------------------------------ */
static_assert(sizeof(EdidId) == 12 && alignof(EdidId) == 1);
static_assert(offsetof(EdidId, valid) == 10 && offsetof(EdidId, port) == 11);
static_assert(sizeof(Monitor) == 40 && alignof(Monitor) == 4);
static_assert(offsetof(Monitor, ddc_seen) == 1 && offsetof(Monitor, id) == 2);
static_assert(offsetof(Monitor, pending) == 14 && offsetof(Monitor, ok_streak) == 28);
static_assert(offsetof(Monitor, fail_streak) == 32 && offsetof(Monitor, since_retry_ms) == 36);
static_assert(sizeof(Mode) == 8 && offsetof(Mode, h) == 4);

/* Framebuffer sizes to ask the firmware for, in order: pi5_res boot-arg, the monitor's preferred
 * EDID mode, 1920x1080, 1024x768. Duplicates and out-of-range sizes are dropped. */
inline uint32_t scanout_candidates(uint32_t boot_w, uint32_t boot_h, uint32_t edid_w, uint32_t edid_h,
                                   Mode out[4]) noexcept {
    return pectin_display_candidates({boot_w, boot_h}, {edid_w, edid_h}, out);
}

/* --------------------------------------------------------------------------------------------
 * Notification registrations of the IOMobileFramebuffer user clients.
 * Port is the kernel send right handed to registerNotificationPort (owned by the table once
 * accepted); release(port) drops it.
 * ------------------------------------------------------------------------------------------ */
inline constexpr uint32_t kNotifyTypes = 12u;       /* IOMobileFramebufferUserClient: types 0..11 */
/* The types are those IOMobileFramebuffer.framework passes to SetNotify: 0 hot plug, 1 power, 4 CRC,
 * 5 vertical sync, 6 a swap is needed, 9 a reset of the display processor, 11 genlock. */
inline constexpr uint32_t kNotifyHotPlug = 0u;
inline constexpr uint32_t kNotifyVSync = 5u;
/* The frame time a VSync notification reports, in timer ticks. A display often runs faster than the
 * mode its EDID prefers. */
inline uint64_t frame_ticks(uint64_t timer_hz, uint32_t running_mhz, uint32_t preferred_mhz) noexcept {
    return pectin_display_frame_ticks(timer_hz, running_mhz, preferred_mhz);
}

inline constexpr uint32_t kMaxNotifyClients = 16u;   /* bss of the kext is small (24 KiB) */

/* IOReturn values used by the table (iokit/IOKit/IOReturn.h) */
inline constexpr int32_t kRetSuccess = 0;
inline constexpr int32_t kRetBadArgument = static_cast<int32_t>(0xe00002c2u);
inline constexpr int32_t kRetNoResources = static_cast<int32_t>(0xe00002beu);
inline constexpr int32_t kRetNotReady = static_cast<int32_t>(0xe00002d8u);

template <typename Port>
struct NotifyClient {
    const void *uc;                  /* user client, nullptr = free slot */
    Port *ports[kNotifyTypes];
    uint64_t hotplug_callback;       /* userland callout (IOMobileFramebuffer.framework) */
    uint64_t hotplug_refcon;
    uint64_t hotplug_ref[8];         /* OSAsyncReference64 built in the client's own SetNotify call */
    uint64_t vsync_ref[8];           /* OSAsyncReference64 for type 5 VSync/VBL notifications */
    bool hotplug_armed;
    bool vsync_armed;
};

template <typename Port>
struct NotifyTable {
    NotifyClient<Port> c[kMaxNotifyClients]{};

    using Client = NotifyClient<Port>;
    static_assert(kMaxNotifyClients == 16 && kNotifyTypes == 12);
    static_assert(sizeof(Client) == 256 && alignof(Client) == 8);
    static_assert(offsetof(Client, uc) == 0 && offsetof(Client, ports) == 8);
    static_assert(offsetof(Client, hotplug_callback) == 104 && offsetof(Client, hotplug_refcon) == 112);
    static_assert(offsetof(Client, hotplug_ref) == 120 && offsetof(Client, vsync_ref) == 184);
    static_assert(offsetof(Client, hotplug_armed) == 248 && offsetof(Client, vsync_armed) == 249);

    Client *entry(const void *uc, ClientPlan plan) noexcept {
        if (plan.action == ClientAction::missing || plan.action == ClientAction::reject) return nullptr;
        auto &e = c[plan.slot];
        if (plan.action == ClientAction::add) {
            e = Client{};
            e.uc = uc;
        }
        return &e;
    }

    Client *find(const void *uc) noexcept {
        return entry(uc, pectin_display_client(c, uc, ClientRequest::find));
    }

    /* registerNotificationPort(port, type, refcon). On success the table owns `port`; a port
     * registered before for the same type is handed back in *old (to release after unlocking).
     * On failure the caller keeps `port` (MIG releases it). */
    template <typename Release>
    int32_t register_port(const void *uc, uint32_t type, Port *port, Release release) noexcept {
        const auto plan = pectin_display_client(c, uc, ClientRequest::register_port, type, port);
        if (plan.action == ClientAction::reject) return kRetBadArgument;
        Client *e = entry(uc, plan);
        if (!e) return kRetNoResources;
        if (plan.release) release(e->ports[type]);
        if (plan.action == ClientAction::disarm_hotplug) e->hotplug_armed = false;
        if (plan.action == ClientAction::disarm_vsync) e->vsync_armed = false;
        e->ports[type] = port;
        return kRetSuccess;
    }

    /* SetNotify(callback, refcon, type, mask). callback == 0 removes the callout.
     * Supports hot-plug (type 0) and VSync/VBL (type 5); other types are accepted and ignored.
     * Unlike Apple: a client that asks for power changes (type 1) is never told of one.
     * make_ref(port, callback, refcon, ref[8]) builds the async reference (in the kernel:
     * IOUserClient::setAsyncReference64 with the calling task). */
    template <typename MakeRef>
    int32_t set_notify(const void *uc, uint64_t callback, uint64_t refcon, uint32_t type,
                       MakeRef make_ref) noexcept {
        NotifyClient<Port> *e = find(uc);
        const bool registered = type < kNotifyTypes && e && e->ports[type];
        switch (pectin_display_notify(type, callback, registered)) {
            case Notification::reject: return kRetBadArgument;
            case Notification::ignore: return kRetSuccess;
            case Notification::disarm:
                if (e) {
                    if (type == kNotifyHotPlug) e->hotplug_armed = false;
                    else e->vsync_armed = false;
                }
                return kRetSuccess;
            case Notification::not_ready: return kRetNotReady;
            case Notification::arm: break;
        }
        if (type == kNotifyHotPlug) {
            e->hotplug_callback = callback;
            e->hotplug_refcon = refcon;
            for (uint32_t i = 0; i < 8u; ++i) e->hotplug_ref[i] = 0u;
            make_ref(e->ports[kNotifyHotPlug], callback, refcon, e->hotplug_ref);
            e->hotplug_armed = true;
        } else {
            for (uint32_t i = 0; i < 8u; ++i) e->vsync_ref[i] = 0u;
            make_ref(e->ports[kNotifyVSync], callback, refcon, e->vsync_ref);
            e->vsync_armed = true;
        }
        return kRetSuccess;
    }

    /* Client closed or freed: drop every port it registered. */
    template <typename Release>
    void remove(const void *uc, Release release) noexcept {
        const auto plan = pectin_display_client(c, uc, ClientRequest::remove);
        Client *e = entry(uc, plan);
        if (!e) return;
        for (uint32_t t = 0; t < kNotifyTypes; ++t) {
            if (plan.release & (1u << t)) release(e->ports[t]);
        }
        *e = NotifyClient<Port>{};
    }

    /* Calls send(client) for every armed hot-plug callout; returns how many. */
    template <typename Send>
    uint32_t for_each_hotplug(Send send) noexcept {
        uint32_t n = 0u;
        for (auto &e : c) {
            if (e.uc && e.hotplug_armed && e.ports[kNotifyHotPlug]) {
                send(e);
                ++n;
            }
        }
        return n;
    }

    /* Calls send(client) for every armed VSync/VBL callout; returns how many. */
    template <typename Send>
    uint32_t for_each_vsync(Send send) noexcept {
        uint32_t n = 0u;
        for (auto &e : c) {
            if (e.uc && e.vsync_armed && e.ports[kNotifyVSync]) {
                send(e);
                ++n;
            }
        }
        return n;
    }
};

}  // namespace pectin::display::hotplug
