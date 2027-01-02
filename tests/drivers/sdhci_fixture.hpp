#pragma once

// Shared SD card and synchronous callbacks for the speed and startup disk workloads.
#include "../../drivers/storage/sdhci/transfer.hpp"
#include "../../drivers/storage/sdhci/bus.hpp"
#include "../../drivers/storage/sdhci/command.hpp"
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-sdhci/native/retry.hpp"
#include "../../crates/driver-sdhci/native/start.hpp"
#endif
#include <cstring>
#include <cassert>

namespace pectin::sdhci::fixture {

struct Card {
    bus::Capabilities caps{31, 15};
    unsigned switched = 0, clocks = 0, tuning = 0, checks = 0;
    bool time = true, tuned = true, readable = true, selectable = true;
    bus::Capabilities capabilities() { return caps; }
#ifdef PECTIN_CPP_REFERENCE
    bool time_left(const char *) { return time; }
#else
    bool time_left(const char *stage) {
        return !strcmp(stage, "CMD2") || !strcmp(stage, "bus speed switch") || time;
    }
#endif
    bool select(bus::Mode m, unsigned limit) {
#ifdef PECTIN_CPP_REFERENCE
        assert(limit == (m == bus::high_speed ? 0 : caps.limit()));
#else
        // Check the callback independently of the Rust calculation that supplied it.
        const unsigned current = caps.current;
        const unsigned expected = current & 8 ? 3 : current & 4 ? 2 : current & 2 ? 1 : 0;
        assert(limit == (m == bus::high_speed ? 0 : expected));
#endif
        switched = switched * 10 + m;
        return selectable;
    }
    void control(bus::Mode m) { assert(switched % 10 == m); }
    bool clock(unsigned mhz) { ++clocks; return mhz > 0 && mhz <= 200; }
#ifdef PECTIN_CPP_REFERENCE
    void high_speed() {}
#else
    // Both prefix reads complete via PIO. The comparison supplies the
    // fixture's verification result once per mode, as in the reference.
    const RetryOps &retry_ops() const {
        static constexpr EngineOps engine{
            [](uint32_t, uint32_t) noexcept { return true; },
            [](uint32_t reg) noexcept -> uint32_t { return reg == command::interrupt ? 0x23 : 0; },
            [](uint32_t, uint32_t) noexcept {},
            [](uint32_t event, uint64_t, uint32_t) noexcept { return event; },
            [](uint64_t us) noexcept { return us; },
            [](uint64_t) noexcept { return true; },
            [](bool) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
            [](const RetryRequest *) noexcept { return Scatter{}; },
            [](uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t, uint32_t, uint32_t) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept {},
        };
        static constexpr RetryOps ops{
            [](const RetryRequest *) noexcept { return RetrySettings{0, false, false, true}; },
            &engine,
            [](const RetryRequest *) noexcept { return EngineRequest{0, 0, 4, 4, true, true, false, false}; },
            []() noexcept { return false; },
            [](const RetryRequest *) noexcept {},
            [](uint32_t) noexcept {},
            [](uint32_t) noexcept {},
            [](const RetryRequest *, bool) noexcept {},
            []() noexcept { return bus::Health{}; },
            [](bus::Health) noexcept {},
            []() noexcept { return CardKey{}; },
            [](unsigned) noexcept { return false; },
            [](bool) noexcept {},
            [](unsigned) noexcept {},
            [](const RetryRequest *, uint32_t) noexcept { return true; },
            [](bool) noexcept {},
        };
        return ops;
    }
    uint64_t blocks() const { return 4; }
    alignas(4) uint8_t scratch[4096 + 2048]{};
    uint8_t *bounce() { return scratch; }
    const uint8_t *snapshot(uint32_t) { return scratch + 4096; }
    bool matches(const uint8_t *, uint32_t) { return verify(); }
    uint16_t hc2 = 0xffff, mode_control = 0;
    uint32_t hc1 = 0, argument = 0, index = 0;
    void wr32(unsigned offset, uint32_t value) {
        if (offset == command::argument) argument = value;
        if (offset == command::issue) index = value >> 24;
    }
    uint32_t rd32(unsigned) const { return index == 41 ? 0xc0000000u : 0u; }
    bool available(unsigned) const { return true; }
    void recover() {}
    void inhibited(unsigned) {}
    void busy_expired(unsigned) {}
    void receive(uint8_t *data, unsigned bytes) {
        memset(data, 0, bytes);
        if (index == 51 || index == 13) return;
        assert(index == 6 && bytes == 64);
        if (argument == 0x00ffffff) {
            data[13] = caps.access;
            data[7] = caps.current;
        } else {
            const auto mode = bus::Mode(argument & 15);
            data[16] = select(mode, (argument >> 12) & 15) ? uint8_t(mode) : 15;
        }
    }
    uint32_t poll(command::Event event, uint64_t, unsigned) {
        if (index == 19) {
            ++tuning;
            hc2 = (hc2 & ~0xc0) | (tuned ? 0x80 : 0);
        }
        return event;
    }
    uint64_t deadline(uint64_t us) const { return us; }
    bool expired(uint64_t) const { return false; }
    void log_capabilities(bus::Capabilities) {}
    void log_tuning(bus::Mode, unsigned, bus::Tuning, bool) {}
    uint16_t read_control2() const { return hc2; }
    void write_control2(uint16_t value) {
        control(bus::Mode(value & 7));
        hc2 = value;
    }
    uint32_t read_control1() const { return hc1; }
    void write_control1(uint32_t value) { hc1 = value; }
    uint32_t prepare_clock() {
        mode_control = hc2;
        return 200000000;
    }
    bool start_clock(uint32_t hz, uint32_t) { return hz == 400000 || clock(hz / 1000000); }
    ModeRequest request{};
    bus::Selection selected{};
#endif
    bool verify() { ++checks; return readable; }
    bool tune_and_verify(bus::Mode, unsigned) { ++tuning; return tuned && verify(); }
};

#ifndef PECTIN_CPP_REFERENCE
inline constexpr StartOps start{
    []() noexcept { return uint64_t{0}; },
    [](uint32_t) noexcept {},
    [](uint32_t) noexcept {},
    [](const PowerReport *) noexcept {},
    [](bool) noexcept {},
    []() noexcept { return true; },
    [](uint32_t) noexcept {},
    [](const uint32_t *) noexcept {},
    [](uint32_t) noexcept {},
    [](uint64_t, uint64_t) noexcept {},
    []() noexcept {},
    [](const uint8_t *, bool) noexcept {},
    [](uint8_t) noexcept {},
    []() noexcept { return true; },
    [](bool) noexcept { return true; },
    [](void *p) noexcept { return static_cast<Card *>(p)->request; },
    [](void *p, Identification, bus::Selection selected) noexcept { static_cast<Card *>(p)->selected = selected; },
    [](bool) noexcept {},
    []() noexcept {},
    [](bool, uint64_t) noexcept {},
};
#endif

} // namespace pectin::sdhci::fixture
