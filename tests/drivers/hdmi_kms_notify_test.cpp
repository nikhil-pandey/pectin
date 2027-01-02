// SPDX-License-Identifier: MIT
// Run each case in a fresh process to reset cached mappings.
#include <cstdlib>
#include <map>
#include <set>
#include "vma2_kpi.hpp"
#include "io_sync.hpp"
#include "hdmi_kms_bcm2712.hpp"
#include "bcm2712_resources.hpp"
#include "core_positions.hpp"
// Preserve the native EDID, DDC and monitor layout checks from hotplug_host_test.cpp.
#include "../../crates/driver-display/native/edid_modes.hpp"
#include "../../crates/platform-mailbox-channel/native/channel.hpp"
#include "display_hotplug.hpp"
#include "scanout.hpp"

using namespace pectin;
namespace banks = pectin::bcm2712_resources;
namespace {
// The Rust workload checks every destination pixel. Check the actual native
// row callbacks against its boot markers at both transfer widths.
static_assert([] {
    constexpr uint32_t pixel = 0xff123456;
    constexpr uint64_t pair = 0xffabcdef'ff000000ULL;
    uint32_t single{};
    uint64_t aligned{};
    display::scanout::rows.copy32(&single, &pixel, 1, 0xff000000);
    display::scanout::rows.copy64(&aligned, &pair, 1, 0xff000000'ff000000ULL);
    return single == 0xff123456 && aligned == 0xffabcdef'ff000000ULL;
}());

IOLock engine;
unsigned chip, port;
bool enabled = true;
uint64_t deny;
bool empty_success;
std::set<uint64_t> mapped;
std::map<uint64_t, uint32_t> registers;

using Checks = hdmi_kms::ModeWaits;
constexpr auto avi = packet::Slot<2, 2>::mask;

// The native fixture observes the outputs of the Rust builders. Keep the
// register addresses and expected images independent of those calls.
constexpr uint32_t heads[2][2] = {{0x3c, 0x5c}, {0x110, 0x150}};
constexpr uint64_t controllers[] = {0x107d508200, 0x107d508280};

// The full register and timeout matrices run through the Rust mode setter
// in crates/driver-display/src/tests/kms. Acknowledge the real adapter's
// reads here to exercise its lock, mappings, callback and borrowed records.
struct Registers {
    bool hdmi = true;
    unsigned valve_writes = 0, scheduler_writes = 0, fifo_reads = 0;
    unsigned stop = 0, scheduler = 0, idle = 0, active = 0, enables = 0;

    uint32_t read(uint64_t base, uint32_t off, uint32_t word) {
        const auto &h = port ? banks::hdmi1 : banks::hdmi0;
        const auto &valve = port ? banks::pixelvalve1 : banks::pixelvalve0;
        if (base == valve.base && off == 4 && valve_writes == 1) {
            ++stop;
            assert(stop <= 6);
            return word & ~1u;
        }
        if (base != h.hdmi.base) return word;
        if (off == 0xe8 && scheduler_writes == 2) {
            ++scheduler;
            assert(scheduler <= 201);
            const auto mask = pectin::scheduler::mode_active;
            return hdmi ? word | mask : word & ~mask;
        }
        if (off == 0xcc) {
            auto &count = enables ? active : idle;
            ++count;
            assert(count <= 51);
            return enables ? avi : 0;
        }
        if (off == 0x7c) {
            ++fifo_reads;
            assert(fifo_reads <= 12);
            return word | pectin::fifo::recenter_done;
        }
        return word;
    }

    void write(uint64_t base, uint32_t off, uint32_t value) {
        const auto &h = port ? banks::hdmi1 : banks::hdmi0;
        const auto &valve = port ? banks::pixelvalve1 : banks::pixelvalve0;
        if (base == valve.base && off == 4) ++valve_writes;
        if (base == h.hdmi.base && off == 0xe8) ++scheduler_writes;
        if (base == h.hdmi.base && off == 0xc4 && (value & avi)) ++enables;
        if (base == h.packet.base) assert(idle && !enables);
        if (base == banks::hvs.base && off == heads[chip == 0x54][port]) assert(value == 0x600);
    }
};

struct Trace {
    bool accept{}, notify{};
    unsigned reset_writes{};
    uint32_t reset_values[2]{};
    unsigned locks{}, unlocks{}, denials{}, callbacks{}, accesses{}, writes{}, clocks{}, scdc{};
    uint8_t sink_config{};
    Registers bus{};
} trace;

hdmi_kms::Notification before_program() noexcept {
    assert(engine.held && trace.accept && trace.notify);
    assert(mapped.size() == 10 && trace.accesses == 0 && trace.callbacks == 0);
    ++trace.callbacks;
    return {};
}

// Only the chip ID read belongs to validation. Even the initial PixelValve
// read of the shutdown sequence must follow the callback.
void programming() {
    assert(engine.held && trace.accept && trace.callbacks == unsigned(trace.notify));
    ++trace.accesses;
}
}

IOLock *kpi_IOLockAlloc() { return &engine; }
void kpi_IOLockFree(IOLock *) { assert(false); }
void kpi_IOLockLock(IOLock *lock) {
    assert(lock == &engine && !engine.held);
    engine.held = true;
    ++trace.locks;
}
void kpi_IOLockUnlock(IOLock *lock) {
    assert(lock == &engine && engine.held);
    engine.held = false;
    ++trace.unlocks;
}
int kpi_PE_parse_boot_argn(const char *key, void *out, int length) {
    assert(engine.held && !trace.callbacks && std::strcmp(key, "pi5_kms") == 0);
    assert(length == sizeof(uint32_t));
    *static_cast<uint32_t *>(out) = enabled;
    return 1;
}

bool MmioRegion::map_pages(const IoPages& pages, size_t length) noexcept {
    const uint64_t address = pages.start + pages.displacement;
    assert(engine.held && !trace.callbacks && !trace.accesses);
    if (address == deny) {
        ++trace.denials;
        return empty_success;
    }
    mapped.insert(address);
    base = address;
    bytes = length;
    return true;
}
uint32_t MmioRegion::rd32(uint32_t off) const noexcept {
    assert(valid() && off % 4 == 0 && off + 4ull <= bytes);
    if (base == controllers[port]) {
        assert(off == 0x28 || off == 0x2c);
        return off == 0x2c ? 2u : 0u; // Every SCDC write is acknowledged.
    }
    if (base == banks::hvs.base && off == 0) {
        assert(engine.held && !trace.callbacks);
        return chip;
    }
    programming();
    return trace.bus.read(base, off, registers[base + off]);
}
void MmioRegion::wr32(uint32_t off, uint32_t value) const noexcept {
    assert(valid() && off % 4 == 0 && off + 4ull <= bytes);
    if (base == controllers[port]) {
        if (off == 0) assert(value == 0xa8);
        if (off == 4) {
            assert((value & 0xff) == 0x20);
            trace.sink_config = static_cast<uint8_t>(value >> 8);
            ++trace.scdc;
        }
        return;
    }
    programming();
    ++trace.writes;
    trace.bus.write(base, off, value);
    if (base == banks::dvp_controller.base && off == 4) {
        assert(trace.reset_writes < 2);
        trace.reset_values[trace.reset_writes++] = value;
    }
    registers[base + off] = value;
}

void kpi_IOSleep(unsigned) { programming(); }
void pectin::udelay(uint32_t) noexcept { programming(); }
uint64_t pectin::now_usec() noexcept { return 0; }
static void check_clock(uint32_t id) {
    assert(id == mbox::kClkM2mc || id == mbox::kClkPixelBvb || id == mbox::kClkDisp);
}

// Echo each request through the same property channel as the mode setter.
// The simulated firmware accepts the exact requested rate and enable state.
const mbox::property::Channel *mbox::board_channel() noexcept {
    static uint32_t message, owed, dma[9];
    static constexpr property::Channel channel{
        []() noexcept { return true; },
        []() noexcept { return false; },
        []() noexcept {},
        []() noexcept -> uint64_t { return 0; },
        []() noexcept { return message ? 0u : 0x40000000u; },
        []() noexcept { const auto reply = message; message = 0; return reply; },
        [](uint32_t request) noexcept {
            const auto id = dma[5];
            switch (dma[2]) {
            case 0x30004: // Both maximum queries precede the callback and shutdown.
                assert(engine.held && !trace.callbacks && !trace.accesses);
                dma[6] = 700'000'000;
                break;
            case 0x38001:
                programming();
                assert(dma[6] == 1);
                check_clock(id);
                break;
            case 0x38002:
                programming();
                check_clock(id);
                ++trace.clocks;
                break;
            default:
                assert(false); // No untracked peer in this model.
            }
            dma[1] = 0x80000000;
            dma[4] = 0x80000008;
            message = request;
        },
        []() noexcept { assert(false); },
        [](uint64_t) noexcept { assert(false); },
        &owed,
        [](const uint32_t *words, uint32_t count) noexcept {
            assert(count == 8 || count == 9);
            std::memcpy(dma, words, count * sizeof(uint32_t));
            return 0x06000000u;
        },
        []() noexcept {},
        [](uint32_t *words, uint32_t count) noexcept {
            assert(count == 8 || count == 9);
            std::memcpy(words, dma, count * sizeof(uint32_t));
        },
        [](const char *, uint32_t, uint32_t) noexcept { assert(false); }
    };
    return &channel;
}
bool mbox::scdc_region(uint32_t output, const IoPages *pages, void *region) noexcept {
    programming();
    assert(output == port);
    assert(pages->start + pages->displacement == controllers[output] && pages->length == 16384);
    *static_cast<MmioRegion *>(region) = {controllers[output], 0x58};
    return true;
}

namespace {
constexpr mbox::EdidTiming mode{
    .width = 1920, .height = 1080, .refresh_mhz = 60000,
    .h_blank = 280, .h_fp = 88, .h_sw = 44, .v_blank = 45, .v_fp = 4, .v_sw = 5,
    .pclk_hz = 148'500'000, .flags = mbox::kEdidFlagHPos | mbox::kEdidFlagVPos,
    .vic = 16, .preferred = false, .hdr_peak = 0,
};
void request(bool accept, mbox::EdidTiming t = mode, bool notify = true) {
    trace = {.accept = accept, .notify = notify};
    const uint32_t initial = notify ? 0xaaaaaaaau : 0x55555555u;
    registers[banks::dvp_controller.base + 4] = initial;
    hdmi_kms::ModeSetResult out;
    std::memset(&out, 0xff, sizeof out);
    const bool ok = hdmi_kms::set_mode(port, t, 0x100000000ull, 7680, 0x600, true, true, out,
                                       notify ? before_program : nullptr);
    assert(ok == accept && !engine.held && trace.locks == 1 && trace.unlocks == 1);
    assert(trace.callbacks == unsigned(accept && notify));
    if (ok) {
        assert(out.ok && out.pclk_hz == t.pclk_hz && out.hvs_d0 == (chip == 0x54));
        assert(trace.writes && trace.clocks);
        if (t.pclk_hz == 148'500'000) {
            const auto& device = port ? banks::hdmi1 : banks::hdmi0;
            assert(registers.at(device.phy.base + 0x2c) == 0x407);
            assert(registers.at(device.rm.base + 0x18) == 0x98100000);
        }
        const auto selector = (port ? banks::hdmi1 : banks::hdmi0).reset_selector;
        const uint32_t mask = 1u << selector;
        assert(trace.reset_writes == 2);
        assert(trace.reset_values[0] == (initial | mask));
        assert(trace.reset_values[1] == (initial & ~mask));
        assert(out.waits.checked == 31u);
        assert(out.waits.expired == 0);
        assert(out.pclk_hz == t.pclk_hz);
        assert(trace.bus.scheduler == 1 && trace.bus.fifo_reads == 2);
        if (t.pclk_hz > 340'000'000u) assert(trace.scdc == 2 && trace.sink_config == 3);
    } else {
        const unsigned char zero[sizeof out]{};
        assert(std::memcmp(&out, zero, sizeof out) == 0 && !trace.accesses);
    }
}

}

int main(int argc, char **argv) {
    // The same optional IOLock guard as platform_host_test.cpp at 52d928b2.
    {
        platform::ScopedIoLock guard(&engine);
        platform::ScopedIoLock empty(nullptr);
        assert(engine.held && trace.locks == 1);
    }
    assert(!engine.held && trace.unlocks == 1);
    trace = {};
    assert(argc == 4);
    chip = std::atoi(argv[1]);
    port = std::atoi(argv[2]);
    assert(port < 2);
    const auto &h = port ? banks::hdmi1 : banks::hdmi0;
    const auto &valve = port ? banks::pixelvalve1 : banks::pixelvalve0;
    const banks::Interval regions[] = {banks::hvs, banks::hd, banks::dvp_controller,
        h.hdmi, h.dvp, h.phy, h.rm, h.packet, h.csc, valve};
    const int bank = std::atoi(argv[3]);
    if (bank >= 0) {
        assert(bank < 10);
        deny = regions[bank].base;
        request(false);
        assert(trace.denials == 1);
        empty_success = true;
        request(false); // Mapper claimed success but published no usable view.
        assert(trace.denials == 1);
        empty_success = false;
        deny = 0;
        request(true); // retry partial mappings
        return 0;
    }
    if (chip != 0x53 && chip != 0x54) {
        request(false);
        return 0;
    }
    enabled = false;
    request(false);
    enabled = true;
    const auto selected = port;
    port = 2;
    request(false);
    port = selected;
    auto invalid = mode;
    invalid.width = 0;
    request(false, invalid); // A rejected plan must not trigger the callback.
    request(true);
    request(true, mode, false);

    // A caller may reuse its request during the callback. Program the validated snapshot.
    static auto caller = mode;
    const auto mutate = []() noexcept {
        auto change = before_program();
        caller.width = 640;
        caller.height = 480;
        return change;
    };
    hdmi_kms::ModeSetResult snapshot;
    trace = {.accept = true, .notify = true};
    assert(hdmi_kms::set_mode(port, caller, 0x100000000ull, 7680, 0x600, true, true, snapshot, mutate));
    assert(caller.width == 640 && trace.callbacks == 1 && !engine.held);
    const uint32_t plane[] = {
        chip == 0x54 ? 0x490cc007u : 0x4900c007u, 0, chip == 0x54 ? 0xfff0u : 0x4000fff0u,
        0x0437077f, 0xc0c0c0c0, port ? 0x01000801u : 0x401u, 0, 7680,
    };
    for (unsigned i = 0; i < 8; ++i) assert(snapshot.hvs_primary[i] == plane[i]);

    // DVI skips both AVI waits. Reuse an HDMI result to catch stale bits.
    trace = {.accept = true, .bus = {.hdmi = false}};
    assert(hdmi_kms::set_mode(port, mode, 0x100000000ull, 7680, 0x600, false, false, snapshot, nullptr));
    assert(snapshot.waits.checked == (Checks::valve_stop | Checks::scheduler | Checks::alignment));
    assert(snapshot.ok && snapshot.waits.expired == 0);

    auto high = mode;
    high.pclk_hz = 594'000'000;
    request(true, high);
    assert(trace.scdc);
}
