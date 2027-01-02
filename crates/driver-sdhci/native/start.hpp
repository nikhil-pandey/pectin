#pragma once
#include "bus.hpp"

namespace pectin::aon_gpio { struct Bank; }

namespace pectin::sdhci {

struct PowerReport {
    uint64_t ms;
    uint32_t attempts, cmd55_failures, acmd41_failures, ocr;
    bool v2, ready;
};

struct Identification {
    uint32_t cid3, cid2, version;
};

struct ModeRequest {
    int requested;
    unsigned speed_limit;
    bool low_voltage;
};

struct StartOps {
    uint64_t (*now)() noexcept;
    void (*delay)(uint32_t) noexcept;
    void (*failed)(uint32_t) noexcept;
    void (*report)(const PowerReport *) noexcept;
    void (*high_capacity)(bool) noexcept;
    bool (*enable_voltage)(uint32_t clock) noexcept;
    void (*voltage_ready)(uint32_t) noexcept;
    void (*cid)(const uint32_t *) noexcept;
    void (*rca)(uint32_t) noexcept;
    void (*capacity)(uint64_t, uint64_t) noexcept;
    void (*wide)() noexcept;
    void (*scr)(const uint8_t *, bool) noexcept;
    void (*speed)(uint8_t) noexcept;
    bool (*disable_uhs)() noexcept;
    void (*begin_pass)(bool) noexcept;
    ModeRequest (*mode_request)(void *) noexcept;
    void (*publish)(void *, Identification, bus::Selection) noexcept;
    void (*report_retry)(bool) noexcept;
    bool (*disable_slot)() noexcept;
    void (*finish)(bool, uint64_t) noexcept;
    const aon_gpio::Bank *(*rails)() noexcept;
    bool (*stop_clock)(uint32_t *clock) noexcept;
    bool (*reset_slot)() noexcept;
};

static_assert(sizeof(PowerReport) == 32 && alignof(PowerReport) == 8);
static_assert(offsetof(PowerReport, ms) == 0 && offsetof(PowerReport, attempts) == 8);
static_assert(offsetof(PowerReport, cmd55_failures) == 12 && offsetof(PowerReport, acmd41_failures) == 16);
static_assert(offsetof(PowerReport, ocr) == 20 && offsetof(PowerReport, v2) == 24);
static_assert(offsetof(PowerReport, ready) == 25);
static_assert(sizeof(Identification) == 12 && alignof(Identification) == 4);
static_assert(offsetof(Identification, cid3) == 0 && offsetof(Identification, cid2) == 4);
static_assert(offsetof(Identification, version) == 8);
static_assert(sizeof(ModeRequest) == 12 && alignof(ModeRequest) == 4);
static_assert(offsetof(ModeRequest, requested) == 0 && offsetof(ModeRequest, speed_limit) == 4);
static_assert(offsetof(ModeRequest, low_voltage) == 8);
static_assert(sizeof(StartOps) == 184 && alignof(StartOps) == 8);
static_assert(offsetof(StartOps, now) == 0 && offsetof(StartOps, delay) == 8);
static_assert(offsetof(StartOps, failed) == 16 && offsetof(StartOps, report) == 24);
static_assert(offsetof(StartOps, high_capacity) == 32 && offsetof(StartOps, enable_voltage) == 40);
static_assert(offsetof(StartOps, voltage_ready) == 48 && offsetof(StartOps, cid) == 56);
static_assert(offsetof(StartOps, rca) == 64 && offsetof(StartOps, capacity) == 72);
static_assert(offsetof(StartOps, wide) == 80 && offsetof(StartOps, scr) == 88);
static_assert(offsetof(StartOps, speed) == 96 && offsetof(StartOps, disable_uhs) == 104);
static_assert(offsetof(StartOps, begin_pass) == 112 && offsetof(StartOps, mode_request) == 120);
static_assert(offsetof(StartOps, publish) == 128 && offsetof(StartOps, report_retry) == 136);
static_assert(offsetof(StartOps, disable_slot) == 144 && offsetof(StartOps, finish) == 152);

static_assert(offsetof(StartOps, rails) == 160 && offsetof(StartOps, stop_clock) == 168);
static_assert(offsetof(StartOps, reset_slot) == 176);

extern "C" void pectin_sdhci_power_off(const StartOps *) noexcept;
extern "C" bool pectin_sdhci_initialize(const bus::Card *) noexcept;

} // namespace pectin::sdhci
