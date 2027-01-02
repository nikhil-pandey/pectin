// SPDX-License-Identifier: MIT
#include "platform.hpp"
#include <charconv>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>

namespace pectin {
std::string log_line[2], dma_timeout[2];
template<class... Args> void capture(unsigned index, const char *format, Args... args) {
    char text[512];
    if constexpr (sizeof...(args)) std::snprintf(text, sizeof(text), format, args...);
    else std::snprintf(text, sizeof(text), "%s", format);
    log_line[index] = text;
    if (log_line[index].find("DMA10 did not start") != std::string::npos) dma_timeout[index] = text;
}
template<class... Args> void klog(const char *format, Args... args) { capture(0, format, args...); }
namespace uartlog {
template<class... Args> void log(const char *format, Args... args) { capture(1, format, args...); }
}
}
#include "hdmi_audio_bcm2712.cpp"

using namespace pectin;
using namespace pectin::hdmi_audio;
namespace {
// Independent offsets from the original BCM2712 register trace.
constexpr uint32_t kDvpGateReg = 0x08, kMaiCtl = 0x00;
constexpr uint32_t kScheduler = 0xe8, kHorizontalA = 0xec, kHorizontalB = 0xf0, kHotplug = 0x1c8;
constexpr uint32_t kPacketStatus = 0xcc, kAudioSlotMask = 1u << 4;
constexpr uint32_t kPacketConfig = 0xc4, kPacketEnable = 1u << 16;
constexpr uint32_t kDmaCs = 0x00, kDmaCb = 0x04, kDmaDebug = 0x0c;
constexpr uint32_t kDmaActive = 1u, kDmaError = 1u << 10, kDmaOutstanding = 1u << 25;
constexpr uint32_t kDmaReset = 1u << 23, kDmaProtection = 0x300;
constexpr uint32_t kPhyRef = 0x1c, kPhyPost = 0x28;

// Most cases are about the packet and the link, so they play 16-bit stereo.
bool start(uint32_t hz) { return start(StreamFormat{hz, 2, 16}); }
bool pending() { return g_session.slot.loan.state != 0; }
constexpr LpcmRates kEverything{{{0x7f, 0x7f, 0x7f}, {0x7f, 0x7f, 0x7f}, {0x7f, 0x7f, 0x7f}}};
constexpr uint64_t expected_dma_base = 0x1000010a00ULL;
static_assert(hdmi_dma::registers.address == expected_dma_base);
enum class Event { none, activate, fault };
std::map<uint64_t, uint32_t> regs;
struct Trial {
    Event change;
    unsigned occurrence;
    bool reconnect;
    unsigned hits{}, words{}, starts{}, stale{}, sleeps{}, busy{}, polls{};
    bool changed{}, transient{}, fail_dma{};
    unsigned dma_reads{}, pauses{}, resets{}, shutdown_writes{};
    bool stuck{}, after_reset_busy{};
} trial{};

void signal(Event event) {
    if (trial.change != event || ++trial.hits != trial.occurrence) return;
    trial.changed = true;
    invalidate_link();
    if (trial.reconnect) reconnect_sink(g_sink_port, g_boot_edid, g_boot_edid_length);
    assert(!same_stream_link());
}

void prepare_case(unsigned port, unsigned chip, bool armed) {
    const auto &h = port ? banks::hdmi1 : banks::hdmi0;
    regs.clear();
    regs[h.hdmi.base + kHotplug] = 1;
    regs[h.hdmi.base + kScheduler] = pectin::scheduler::mode_active;
    regs[h.hdmi.base + kPacketConfig] = kPacketEnable | 4u | (armed ? kAudioSlotMask : 0u);
    regs[kDvpClock + kDvpGateReg] = kPorts[port].clock_gate;
    regs[h.rm.base + kRmOffset] = 0x98100000;
    regs[h.phy.base + kPhyRef] = 0x2036;
    regs[h.phy.base + kPhyPost] = 9;
    regs[h.phy.base + kPhyVco] = 0x407;
    regs[h.hdmi.base + kHorizontalA] = 88u << 16 | 1920; // 1080p at 60 Hz
    regs[h.hdmi.base + kHorizontalB] = 148u << 16 | 44;
    for (unsigned i = 0; i < 9; ++i) regs[h.packet.base + kAudioSlotOffset + 4*i] = 123 + i;
    g_sink_state = kSinkReady;
    g_boot_edid_length = 128;
    g_sink_port = port;
    g_hvs_version = chip;
    g_sink_rates = kEverything;
    g_session = {};
    trial = {};
    assert(prepare());
}
}

uint32_t MmioRegion::rd32(uint32_t offset) const noexcept {
    assert(offset % 4 == 0 && offset + 4 <= bytes);
    if (trial.changed && this != &g_dma) ++trial.stale;
    uint32_t value = regs[base + offset];
    if (this == &g_dma && trial.transient) {
        ++trial.dma_reads;
        regs[base + offset] = 0; // Simulate a transient status that clears on read.
    }
    if (this == &g_dma && offset == kDmaCs && trial.fail_dma && (value & kDmaActive))
        value = ++trial.dma_reads <= 100 ? kDmaError : kDmaActive;
    if (this == &g_hdmi && offset == kPacketStatus) {
        ++trial.polls;
        value = regs[base + kPacketConfig] & 0xffff;
        if (trial.busy) {
            --trial.busy;
            value |= kAudioSlotMask;
        }
    }
    signal(Event::fault);
    return value;
}

void MmioRegion::wr32(uint32_t offset, uint32_t value) const noexcept {
    assert(offset % 4 == 0 && offset + 4 <= bytes);
    if (trial.changed && this != &g_dma) ++trial.stale;
    assert(mock_lock.held);
    if (this == &g_packet) {
        assert(!(regs[g_hdmi.base + kPacketConfig] & kAudioSlotMask));
        assert(regs[g_hdmi.base + kPacketConfig] & kPacketEnable);
        ++trial.words;
    }
    regs[base + offset] = value;
    if (this != &g_dma) return;
    if (offset == kDmaCb) {
        assert(!trial.changed);
    } else if (offset == kDmaCs && (value & kDmaActive)) {
        assert(!trial.changed);
        ++trial.starts;
        signal(Event::activate);
    } else if (offset == kDmaCs) {
        assert(value == (trial.shutdown_writes == 0 ? g_dma_config : kDmaProtection));
        ++trial.shutdown_writes;
    } else {
        assert(offset == kDmaDebug && (value & kDmaReset) && trial.shutdown_writes == 2);
        ++trial.resets;
        if (trial.fail_dma) trial.busy = 0;
        if (!trial.stuck) regs[base + kDmaCb] = 0;
        if (trial.after_reset_busy) regs[base + kDmaCs] |= kDmaOutstanding;
    }
}

void pectin::kpi_IOSleep(uint32_t ms) {
    assert(ms == 1);
    ++trial.sleeps;
}
void pectin::kpi_IODelay(uint32_t us) {
    assert(us == 10);
    ++trial.pauses;
}

namespace {
unsigned g_sink_changes;
void count_sink_change(void *) noexcept { ++g_sink_changes; }

void check_sink() {
    // A mode with a short blanking, such as 1440p with reduced blanking, has room for fewer packets.
    prepare_case(0, 0x54, true);
    LpcmRates rates;
    assert(offered_rates(rates) && rates == kEverything);
    regs[g_hdmi.base + kHorizontalA] = 8u << 16 | 2560;
    regs[g_hdmi.base + kHorizontalB] = 40u << 16 | 32;
    trial = {};
    assert(offered_rates(rates) && rates == (LpcmRates{{{0x7f, 0x7f, 0x7f}}}));
    regs[g_hdmi.base + kHotplug] = 0;
    assert(!offered_rates(rates));

    // Preserve delivery through the native callback across a reconnect.
    prepare_case(0, 0x54, true);
    set_sink_callback(count_sink_change, nullptr);
    reconnect_sink(0, g_boot_edid, g_boot_edid_length);
    assert(g_sink_changes == 0);
    invalidate_link();
    assert(g_sink_changes == 0);
    reconnect_sink(0, g_boot_edid, g_boot_edid_length);
    assert(g_sink_changes == 1);
    set_sink_callback(nullptr, nullptr);
    std::puts("PASS short blanking, hotplug and sink change callback");
}

// A direct run has no shard environment and covers the whole workload.
bool read_shard(unsigned &shard, unsigned &shards) {
    const char *index = std::getenv("TEST_SHARD_INDEX");
    const char *total = std::getenv("TEST_TOTAL_SHARDS");
    const char *path = std::getenv("TEST_SHARD_STATUS_FILE");
    if (!index && !total && !path) return true;

    const auto parse = [](const char *text, unsigned &value) {
        if (!text) return false;
        const char *end = text + std::strlen(text);
        const auto [next, error] = std::from_chars(text, end, value);
        return error == std::errc{} && next == end;
    };
    if (!path || !parse(index, shard) || !parse(total, shards) || shard >= shards) return false;
    auto *status = std::fopen(path, "w");
    return status && std::fclose(status) == 0;
}
}

int main() {
    unsigned shard = 0, shards = 1;
    if (!read_shard(shard, shards)) {
        std::fputs("Invalid Bazel shard parameters or unwritable shard status file\n", stderr);
        return 1;
    }
    if (shard == 0) {
        lock_available = false;
        prepare_case(0, 0x53, true);
        const auto untouched = regs;
        assert(!start(48000) && !stop() && !stop_transport());
        assert(regs == untouched && !mock_lock.held);
        lock_available = true;
        check_sink();
    }
    unsigned scenario = 0, cases = 0;
    for (unsigned port : {0, 1}) for (unsigned chip : {0x53, 0x54})
    for (bool armed : {false, true}) for (uint32_t hz : {48000u, 44100u, 32000u, 96000u, 88200u, 192000u, 176400u}) {
        if (scenario++ % shards != shard) continue;
        const auto init = [&] { prepare_case(port, chip, armed); };
        for (bool reconnect : {false, true}) {
            // Keep the native pinned-buffer and restart guards at activation.
            // link/tests/events.rs injects all four DMA interruptions.
            for (unsigned failure : {0, 1, 2}) {
                init();
                trial = {Event::activate, 1, reconnect};
                trial.stuck = failure == 1;
                trial.after_reset_busy = failure == 2;
                assert(!start(hz) && trial.changed && !trial.stale);
                assert(trial.starts == 1);
                assert(trial.resets == 1 && trial.shutdown_writes == 2);
                assert(trial.pauses == (trial.stuck ? 100u : 0u));
                assert(!g_session.owned && g_session.dma_stuck == bool(failure) && g_buffer.valid());
                assert(bool(regs[expected_dma_base + kDmaCb]) == trial.stuck);
                // A failed DMA cleanup blocks retry even if MAI has since become idle.
                // A retained MAI enable also prevents a new start on a healthy channel.
                if (!reconnect) reconnect_sink(port, g_boot_edid, g_boot_edid_length);
                if (failure) regs[g_mai.base + kMaiCtl] = 0;
                trial = {};
                assert(!start(hz) && !trial.starts && !trial.resets && !trial.words);
                if (!failure) {
                    // Simulate the interface returning to idle, with no reset by the old stream.
                    regs[g_mai.base + kMaiCtl] = 0;
                    assert(start(hz) && trial.starts == 1 && stop());
                }
                ++cases;
            }
            // Eight DMA reads, two presence reads and five MAI/packet reads.
            for (unsigned step = 1; step <= 15; ++step) {
                init();
                assert(start(hz));
                trial = {Event::fault, step, reconnect};
                log_transport_state(true);
                assert(trial.changed && !trial.stale && trial.hits == (step < 8 ? 8 : step));
                assert(log_line[0] == log_line[1] && log_line[0].find("DMA10 fault") != std::string::npos);
                assert(stop() && !trial.stale);
                ++cases;
            }
        }
        for (bool active : {false, true}) {
            init();
            assert(start(hz));
            trial = {Event::fault, 16, false};
            log_transport_state(active);
            assert(!trial.changed && trial.hits == (active ? 15u : 8u));
            assert(log_line[0] == log_line[1]);
            assert(log_line[0].find(active ? "fault MAI_CTL=" : "DMA10 fault") != std::string::npos);
            trial = {};
            assert(stop());
            ++cases;
        }
        for (auto offset : {kDmaCb, kDmaCs}) {
            init();
            regs[expected_dma_base + offset] = 1;
            trial.transient = true;
            assert(!start(hz) && !trial.starts && !trial.words && trial.dma_reads == 3);
            assert(log_line[0] == log_line[1]);
            assert(log_line[0].find(offset == kDmaCb ? "CB=0x00000001" : "CS=0x00000001") != std::string::npos);
            ++cases;
        }
        init();
        dma_timeout[0].clear();
        dma_timeout[1].clear();
        trial.fail_dma = true;
        assert(!start(hz) && trial.starts == 1 && !g_session.owned && !g_session.dma_stuck);
        assert(trial.dma_reads == 100 && trial.pauses == 100);
        assert(dma_timeout[0] == dma_timeout[1] && dma_timeout[0].find("CS=0x00000400") != std::string::npos);
        assert(log_line[0] == log_line[1]);
        ++cases;
        auto original_packet = [&] {
            for (unsigned i = 0; i < 9; ++i)
                assert(regs[g_packet.base + kAudioSlotOffset + 4*i] == 123 + i);
            assert(bool(regs[g_hdmi.base + kPacketConfig] & kAudioSlotMask) == armed);
        };
        init();
        assert(start(hz) && pending());
        assert(stop_transport() && !mock_lock.held && !pending());
        original_packet();
        ++cases;

        // link/tests/packet.rs checks changed owners and the full retry
        // sequence. Keep the native delay callbacks and both log outputs.
        for (unsigned busy : {0, 99, 100, 101, 102}) {
            init();
            assert(start(hz));
            trial = {};
            trial.busy = busy;
            assert(stop() == (busy < 100));
            assert(pending() == (busy >= 100));
            assert(log_line[0] == log_line[1]);
            assert(trial.polls == (busy < 100 ? busy + 1 : 100));
            assert(trial.sleeps == (busy < 100 ? busy : 100));
            if (busy < 100) {
                assert(trial.words == 9);
                original_packet();
            } else {
                assert(!trial.words);
                assert(log_line[0].find("restore timed out, status=0x00000014") != std::string::npos);
            }
            ++cases;
        }
    }
    std::printf("PASS %u HDMI audio packet and timeout cases\n", cases);
}
