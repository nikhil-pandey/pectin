// Native hot-plug checks for boot pixels, firmware descriptors, monitor and mode
// records, and IOMobileFramebuffer notification rights. See run_hotplug_tests.sh.
#include <stdio.h>
#include <vector>
#include <string.h>

#include "display_hotplug.hpp"
#include "display_firmware_scanout.hpp"
// Check the monitor record and DDC callback layouts against vc_mailbox.hpp.
#include "../../crates/driver-display/native/edid_modes.hpp"

using namespace pectin::display::hotplug;

static int g_fail = 0;
#define CHECK(name, cond)                                                     \
    do {                                                                      \
        if (cond) printf("PASS %s\n", name);                                  \
        else { printf("FAIL %s (line %d)\n", name, __LINE__); ++g_fail; }      \
    } while (0)

/* EDID block-0 head: header, manufacturer (bytes 8-9), product (10-11), serial (12-15) */
static void make_head(uint8_t out[32], uint16_t product, uint32_t serial) {
    static const uint8_t hdr[8] = {0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0};
    memset(out, 0, 32);
    memcpy(out, hdr, 8);
    out[8] = 0x30; out[9] = 0xE4;  /* "LGD" style mfg */
    out[10] = product & 0xFF; out[11] = product >> 8;
    for (int i = 0; i < 4; ++i) out[12 + i] = (serial >> (8 * i)) & 0xFF;
    out[16] = 10; out[17] = 34;
}

static EdidId id_of(uint16_t product, uint32_t serial, uint32_t port = 0u) {
    uint8_t h[32];
    make_head(h, product, serial);
    return edid_id_from(h, port);
}

static const EdidId kNone{};

static Event probe(Monitor &m, bool ok, const EdidId &id = kNone) {
    return m.on_probe(ok, id, pectin_display_schedule(&m).interval_ms);
}

static void test_boot_frame() {
    using namespace pectin::display;
    // A padded firmware frame with a marker on either side of the center.
    constexpr unsigned pitch = 1936;
    std::vector<uint32_t> pixels(pitch * 1080, 0xff000000);
    for (unsigned y = 0; y < 1080; ++y) pixels[y * pitch + 1920] = 0xffffffff;
    pixels[539 * pitch + 959] = 0xff123456;
    pixels[540 * pitch + 960] = 0xffabcdef;
    scanout::Image source{reinterpret_cast<const uint8_t *>(pixels.data()), 1920, 1080,
                          pitch * 4, pixels.size() * 4};
    const auto check = [&](unsigned w, unsigned h) {
        const unsigned row = (w + 15) & ~15u;
        std::vector<uint32_t> out(row * h);
        scanout::Canvas target{reinterpret_cast<uint8_t *>(out.data()), w, h, row * 4};
        if (!copy_boot_frame(source, target)) return false;
        const unsigned center = (h / 2) * row + w / 2;
        for (unsigned i = 0; i < out.size(); ++i) {
            if (i == center && out[i] != 0xffabcdef) return false;
            if (i == center - row - 1 && out[i] != 0xff123456) return false;
            if (i != center && i != center - row - 1 && (out[i] & 0xffffff)) return false;
        }
        return true;
    };
    CHECK("same-mode KMS takeover retains the boot image", check(1920, 1080));
    CHECK("720p crops the margins without scaling", check(1280, 720));
    CHECK("ultrawide boot preserves the center and excludes row padding", check(2560, 1080));
    CHECK("4K boot keeps the image at its original pixel size", check(3840, 2160));
    CHECK("odd width, padded target and taller output", check(1365, 1200));

    uint32_t sentinel = 0x12345678;
    scanout::Canvas small{reinterpret_cast<uint8_t *>(&sentinel), 1, 1, 4};
    --source.bytes;
    CHECK("short firmware mapping rejected before writing",
          !copy_boot_frame(source, small) && sentinel == 0x12345678);
}

static void test_firmware_scanouts() {
    using namespace pectin::display;
    constexpr uint32_t page = 16384u;
    const pectin::mbox::DisplaySettings mode{1920u, 1080u, 32u, 7680u, 1920u, 1080u};
    const HvsPlane hdmi0{0x3f400000ULL, 1920u, 1080u, 0u};
    const HvsPlane hdmi1{0x3ec00000ULL, 1920u, 1080u, 7680u};
    FramebufferDesc first{}, second{};
    CHECK("Cam Link descriptor uses firmware stride when the HVS field is zero",
          firmware_scanout_desc<page>(mode, hdmi0, first) &&
          first.phys_addr == hdmi0.address && first.stride == 7680u && first.size == 8294400u);
    CHECK("Dell descriptor matches the second live firmware buffer",
          firmware_scanout_desc<page>(mode, hdmi1, second) && second.phys_addr == hdmi1.address);
    CHECK("the two observed buffers have distinct mapping pages", firmware_scanouts_disjoint<page>(first, second));
    CHECK("a shared framebuffer is rejected", !firmware_scanouts_disjoint<page>(first, first));

    HvsPlane bad = hdmi1;
    bad.pitch = 4096u;
    FramebufferDesc ignored{};
    CHECK("an inconsistent nonzero HVS pitch is rejected", !firmware_scanout_desc<page>(mode, bad, ignored));
    bad = hdmi1;
    bad.address = 0x3fff0000ULL;
    CHECK("a span crossing the firmware aperture is rejected", !firmware_scanout_desc<page>(mode, bad, ignored));
    bad = hdmi1;
    bad.width = 640u;
    CHECK("a 640-wide HVS plane cannot stand in for the firmware 1080p buffer",
          !firmware_scanout_desc<page>(mode, bad, ignored));
    auto overlapping = second;
    overlapping.phys_addr = first.phys_addr + page;
    CHECK("separate addresses on overlapping pages are rejected", !firmware_scanouts_disjoint<page>(first, overlapping));
}

static void test_native_display_swap() {
    using namespace pectin::display;
    const FramebufferDesc hdmi0{0x3f400000ULL, 1920u, 1080u, 7680u, 8294400u};
    const FramebufferDesc hdmi1{0x3ec00000ULL, 1920u, 1080u, 7680u, 8294400u};
    const uint32_t full[4] = {0, 0, 1920, 1080};
    const uint32_t crop[4] = {1, 0, 1920, 1080};
    const uint32_t scaled[4] = {0, 0, 1280, 720};
    CHECK("native swap rectangles match either same-size output", native_display_swap(hdmi0, full, full) &&
          native_display_swap(hdmi1, full, full));
    CHECK("partial source or destination is rejected for native TFU",
          !native_display_swap(hdmi1, crop, full) && !native_display_swap(hdmi1, full, scaled));
}

static void test_edid_id() {
    uint8_t h[32];
    make_head(h, 0x1234, 7);
    EdidId a = edid_id_from(h, 0u);
    CHECK("edid header accepted", a.valid);
    CHECK("identity = bytes 8..17", a.b[0] == 0x30 && a.b[2] == 0x34 && a.b[3] == 0x12 && a.b[4] == 7);
    h[0] = 0x01;
    CHECK("bad header -> invalid identity", !edid_id_from(h, 0u).valid);
    CHECK("null -> invalid identity", !edid_id_from(nullptr, 0u).valid);
}

// Exercise the monitor record through boot, probe, failed read and report,
// including the schedule returned by value for each connector.
static void test_failed_first_edid() {
    const auto awaiting = [](const Monitor &m) {
        return pectin_display_schedule(&m, nullptr, false, 0, true).count == 1u;
    };
    for (uint32_t port = 0; port < 2; ++port) {
        const auto mon = id_of(123, 456, port);
        const auto replacement = id_of(123, 457, port);
        Monitor m;
        m.boot(true, false, kNone);
        for (unsigned attempt = 0; attempt < 3; ++attempt) {
            CHECK("known boot port remains selected", awaiting(m));
            CHECK("one answer cannot retrigger a full read", probe(m, true, mon) == Event::kNone);
            CHECK("two answers retry the full read", probe(m, true, mon) == Event::kChanged);
            m.first_edid_failed();
            CHECK("firmware scanout stays connected", m.state == State::kConnected && m.ddc_seen);
        }
        CHECK("a single missed poll is tolerated", probe(m, false) == Event::kNone);
        CHECK("first pending identity", probe(m, true, mon) == Event::kNone);
        CHECK("a different identity restarts confirmation", probe(m, true, replacement) == Event::kNone);
        CHECK("the replacement can succeed", probe(m, true, replacement) == Event::kChanged);
        m.connected(replacement);
        CHECK("no more full reads after success", !awaiting(m) &&
              probe(m, true, replacement) == Event::kNone);

        m.boot(true, false, kNone);
        CHECK("second boot first probe", probe(m, true, mon) == Event::kNone);
        CHECK("second boot confirmed", probe(m, true, mon) == Event::kChanged);
        m.first_edid_failed();
        CHECK("two misses keep scanout", probe(m, false) == Event::kNone && probe(m, false) == Event::kNone);
        CHECK("third miss disconnects", probe(m, false) == Event::kDisconnect && !awaiting(m));
        CHECK("can reconnect on other port", probe(m, true, id_of(123, 456, port ^ 1)) == Event::kNone &&
              probe(m, true, id_of(123, 456, port ^ 1)) == Event::kConnect);
    }
}

static void test_modes() {
    Mode c[4];
    uint32_t n = scanout_candidates(0, 0, 1920, 1080, c);
    CHECK("edid 1080p: 1080p then 1024x768", n == 2 && c[0].w == 1920 && c[1].w == 1024);
    n = scanout_candidates(1280, 720, 2560, 1440, c);
    CHECK("pi5_res first, edid, 1080p, 768", n == 4 && c[0].w == 1280 && c[1].w == 2560 && c[2].w == 1920 && c[3].w == 1024);
    n = scanout_candidates(0, 0, 5120, 2880, c);
    CHECK("5K preferred dropped (over 4K)", n == 2 && c[0].w == 1920);
    n = scanout_candidates(0, 0, 0, 0, c);
    CHECK("no EDID mode: 1080p, 768", n == 2);
    n = scanout_candidates(1024, 768, 1024, 768, c);
    CHECK("duplicates dropped", n == 2 && c[0].w == 1024 && c[1].w == 1920);
}

struct FakePort { int id; };

static void test_notify_table() {
    static NotifyTable<FakePort> t;   /* large: keep off the stack like the kext's global */
    FakePort p1{1}, p2{2}, p3{3};
    int u1 = 0, u2 = 0;
    int released[8]; int nrel = 0;
    auto rel = [&](FakePort *p) { released[nrel++] = p->id; };
    int made = 0;
    auto mk = [&](FakePort *p, uint64_t cb, uint64_t rf, uint64_t ref[8]) {
        ++made; ref[0] = static_cast<uint64_t>(p->id) | 1u; ref[1] = cb; ref[2] = rf;
    };

    CHECK("SetNotify before port -> not ready", t.set_notify(&u1, 0x1000, 7, 0, mk) == kRetNotReady);
    CHECK("bad type rejected", t.register_port(&u1, 12, &p1, rel) == kRetBadArgument);
    CHECK("bad SetNotify type rejected", t.set_notify(&u1, 0x1000, 7, 12, mk) == kRetBadArgument);
    CHECK("register type 0", t.register_port(&u1, 0, &p1, rel) == kRetSuccess && nrel == 0);
    CHECK("register type 5", t.register_port(&u1, 5, &p2, rel) == kRetSuccess);
    CHECK("type 2 SetNotify accepted, not armed", t.set_notify(&u1, 0x2000, 8, 2, mk) == kRetSuccess && made == 0);
    CHECK("type 1 (power) SetNotify accepted, never sent a vsync",
          t.set_notify(&u1, 0x2000, 8, 1, mk) == kRetSuccess && made == 0 &&
          t.for_each_vsync([&](NotifyClient<FakePort> &) {}) == 0);
    CHECK("arm vsync (type 5)", t.set_notify(&u1, 0x2000, 8, 5, mk) == kRetSuccess && made == 1);
    CHECK("one armed vsync callout", t.for_each_vsync([&](NotifyClient<FakePort> &) {}) == 1);
    CHECK("disarm vsync (type 5)", t.set_notify(&u1, 0, 0, 5, mk) == kRetSuccess && t.for_each_vsync([&](NotifyClient<FakePort> &) {}) == 0);
    CHECK("arm hot-plug", t.set_notify(&u1, 0x1000, 7, 0, mk) == kRetSuccess && made == 2);
    NotifyClient<FakePort> *e = t.find(&u1);
    CHECK("async ref built from port/cb/refcon", e && e->hotplug_ref[0] == 1u && e->hotplug_ref[1] == 0x1000 && e->hotplug_ref[2] == 7);
    uint32_t sent = t.for_each_hotplug([&](NotifyClient<FakePort> &) {});
    CHECK("one armed callout", sent == 1);
    CHECK("same port again: no release", t.register_port(&u1, 0, &p1, rel) == kRetSuccess && nrel == 0 && e->hotplug_armed);
    CHECK("new port releases old, disarms", t.register_port(&u1, 0, &p3, rel) == kRetSuccess && nrel == 1 && released[0] == 1 && !e->hotplug_armed);
    CHECK("disarmed: nothing sent", t.for_each_hotplug([&](NotifyClient<FakePort> &) {}) == 0);
    CHECK("rearm", t.set_notify(&u1, 0x1000, 7, 0, mk) == kRetSuccess && e->hotplug_ref[0] == 3u);
    CHECK("callback 0 disarms", t.set_notify(&u1, 0, 0, 0, mk) == kRetSuccess && !e->hotplug_armed);
    t.set_notify(&u1, 0x1000, 7, 0, mk);
    t.register_port(&u2, 0, &p2, rel);
    t.set_notify(&u2, 0x3000, 9, 0, mk);
    CHECK("two clients armed", t.for_each_hotplug([&](NotifyClient<FakePort> &) {}) == 2);
    nrel = 0;
    t.remove(&u1, rel);
    CHECK("close releases both ports of the client", nrel == 2);
    CHECK("closed client gone", t.find(&u1) == nullptr);
    CHECK("other client still armed", t.for_each_hotplug([&](NotifyClient<FakePort> &) {}) == 1);
    t.remove(&u1, rel);
    CHECK("double close harmless", nrel == 2);
    t.remove(&u2, rel);
    nrel = 0;

    int users[kMaxNotifyClients + 1];
    bool all_ok = true;
    for (uint32_t i = 0; i < kMaxNotifyClients; ++i) all_ok &= t.register_port(&users[i], 0, &p1, rel) == kRetSuccess;
    CHECK("table holds kMaxNotifyClients", all_ok);
    CHECK("table full -> no resources (MIG keeps the port)", t.register_port(&users[kMaxNotifyClients], 0, &p2, rel) == kRetNoResources && nrel == 0);
    t.remove(&users[3], rel);
    CHECK("slot freed on close is reused", t.register_port(&users[kMaxNotifyClients], 0, &p2, rel) == kRetSuccess);
    CHECK("null client rejected", t.register_port(nullptr, 0, &p1, rel) == kRetBadArgument);
}

int main() {
    test_boot_frame();
    test_firmware_scanouts();
    test_native_display_swap();
    test_edid_id();
    test_failed_first_edid();
    test_modes();
    test_notify_table();
    printf("failures: %d\n", g_fail);
    return g_fail;
}
