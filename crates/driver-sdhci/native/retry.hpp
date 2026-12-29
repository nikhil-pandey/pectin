#pragma once
#include "bus.hpp"
#include "card.hpp"
#include "engine.hpp"

namespace pectin::sdhci {

struct RetrySettings {
    uint32_t mhz;
    bool adma, low_voltage, recovering;
};

// Only the transfer and its diagnostics need the caller's buffer context.
// Controller operations use the serialized slot, even for nested verification.
struct RetryOps {
    RetrySettings (*settings)(const RetryRequest *) noexcept;
    const EngineOps *engine;
    EngineRequest (*request)(const RetryRequest *) noexcept;
    bool (*absent)() noexcept;
    void (*removed)(const RetryRequest *) noexcept;
    void (*retune_failed)(uint32_t) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    void (*failed)(const RetryRequest *, bool) noexcept;
    bus::Health (*health)() noexcept;
    void (*publish)(bus::Health) noexcept;
    CardKey (*identity)() noexcept;
    bool (*begin)(unsigned) noexcept;
    void (*finish)(bool) noexcept;
    void (*offline)(unsigned) noexcept;
    bool (*admit)(const RetryRequest *, uint32_t) noexcept;
    void (*activity)(bool) noexcept;
};

static_assert(sizeof(RetrySettings) == 8 && alignof(RetrySettings) == 4);
static_assert(offsetof(RetrySettings, mhz) == 0 && offsetof(RetrySettings, adma) == 4);
static_assert(offsetof(RetrySettings, low_voltage) == 5 && offsetof(RetrySettings, recovering) == 6);
static_assert(sizeof(RetryOps) == 128 && alignof(RetryOps) == 8);
static_assert(offsetof(RetryOps, settings) == 0 && offsetof(RetryOps, engine) == 8);
static_assert(offsetof(RetryOps, request) == 16 && offsetof(RetryOps, absent) == 24);
static_assert(offsetof(RetryOps, removed) == 32 && offsetof(RetryOps, retune_failed) == 40);
static_assert(offsetof(RetryOps, delay_us) == 48 && offsetof(RetryOps, failed) == 56);
static_assert(offsetof(RetryOps, health) == 64 && offsetof(RetryOps, publish) == 72);
static_assert(offsetof(RetryOps, identity) == 80 && offsetof(RetryOps, begin) == 88);
static_assert(offsetof(RetryOps, finish) == 96 && offsetof(RetryOps, offline) == 104);
static_assert(offsetof(RetryOps, admit) == 112 && offsetof(RetryOps, activity) == 120);

extern "C" bool pectin_sdhci_retry(const bus::Card *, uint64_t, uint32_t, bool, uint8_t *) noexcept;

} // namespace pectin::sdhci
