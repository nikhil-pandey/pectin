#pragma once

// Synchronous PIO for the native startup disk probe. Its card never needs
// identification, tuning or a speed switch, but the live ABI requires
// complete command, tuning and initialization callback tables.
#include "../../crates/driver-sdhci/native/retry.hpp"
#include "../../crates/driver-sdhci/native/start.hpp"
#include <cstring>

namespace pectin::sdhci::fixture {

struct Card {
    uint8_t *buffer;
    bool time_left(const char *) const { return true; }

    // The disk probe supplies the GPT image and tracks each transferred block.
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
            [](bool, uint32_t *, uint32_t *) noexcept -> const aon_gpio::Bank * { return nullptr; },
        };
        return ops;
    }
    uint64_t blocks() const { return 128; }
    uint8_t *bounce() { return buffer; }
    const uint8_t *snapshot(uint32_t) { return buffer + 4096; }
    bool matches(const uint8_t *, uint32_t) { return true; }
    void wr32(unsigned, uint32_t) {}
    uint32_t rd32(unsigned) const { return 0; }
    bool available(unsigned) const { return true; }
    void recover() {}
    void inhibited(unsigned) {}
    void busy_expired(unsigned) {}
    void receive(uint8_t *data, unsigned bytes) { memset(data, 0, bytes); }
    uint32_t poll(command::Event event, uint64_t, unsigned) { return event; }
    uint64_t deadline(uint64_t us) const { return us; }
    bool expired(uint64_t) const { return false; }
    void log_capabilities(bus::Capabilities) {}
    void log_tuning(bus::Mode, unsigned, bus::Tuning, bool) {}
    uint16_t read_control2() const { return 0xffff; }
    void write_control2(uint16_t) {}
    uint32_t read_control1() const { return 0; }
    void write_control1(uint32_t) {}
    uint32_t prepare_clock() { return 200000000; }
    bool start_clock(uint32_t, uint32_t) { return true; }
};

inline constexpr StartOps start{
    []() noexcept { return uint64_t{0}; },
    [](uint32_t) noexcept {},
    [](uint32_t) noexcept {},
    [](const PowerReport *) noexcept {},
    [](bool) noexcept {},
    [](uint32_t) noexcept { return true; },
    [](uint32_t) noexcept {},
    [](const uint32_t *) noexcept {},
    [](uint32_t) noexcept {},
    [](uint64_t, uint64_t) noexcept {},
    []() noexcept {},
    [](const uint8_t *, bool) noexcept {},
    [](uint8_t) noexcept {},
    []() noexcept { return true; },
    [](bool) noexcept {},
    [](void *) noexcept { return ModeRequest{}; },
    [](void *, Identification, bus::Selection) noexcept {},
    [](bool) noexcept {},
    []() noexcept { return true; },
    [](bool, uint64_t) noexcept {},
    []() noexcept -> const aon_gpio::Bank * { return nullptr; },
    [](uint32_t *) noexcept { return true; },
    []() noexcept { return true; },
};

} // namespace pectin::sdhci::fixture
