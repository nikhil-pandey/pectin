#pragma once
#include "bus.hpp"

namespace pectin::sdhci {

struct PowerReport {
    uint64_t ms;
    uint32_t attempts, cmd55_failures, acmd41_failures, ocr;
    bool v2, ready, no_response;
};

struct Identification {
    uint32_t cid3, cid2, version;
    bool ok;
};

struct StartOps {
    uint64_t (*now)() noexcept;
    void (*delay)(uint32_t) noexcept;
    void (*failed)(uint32_t) noexcept;
    void (*report)(const PowerReport *) noexcept;
    void (*high_capacity)(bool) noexcept;
    bool (*switch_voltage)() noexcept;
    void (*voltage_ready)(uint32_t) noexcept;
    bool (*time_left)() noexcept;
    void (*cid)(const uint32_t *) noexcept;
    void (*rca)(uint32_t) noexcept;
    void (*capacity)(uint64_t, uint64_t) noexcept;
    void (*wide)() noexcept;
    void (*scr)(const uint8_t *, bool) noexcept;
    void (*speed)(uint8_t) noexcept;
};

static_assert(sizeof(PowerReport) == 32 && alignof(PowerReport) == 8);
static_assert(offsetof(PowerReport, ms) == 0 && offsetof(PowerReport, attempts) == 8);
static_assert(offsetof(PowerReport, cmd55_failures) == 12 && offsetof(PowerReport, acmd41_failures) == 16);
static_assert(offsetof(PowerReport, ocr) == 20 && offsetof(PowerReport, v2) == 24);
static_assert(offsetof(PowerReport, ready) == 25 && offsetof(PowerReport, no_response) == 26);
static_assert(sizeof(Identification) == 16 && alignof(Identification) == 4);
static_assert(offsetof(Identification, cid3) == 0 && offsetof(Identification, cid2) == 4);
static_assert(offsetof(Identification, version) == 8 && offsetof(Identification, ok) == 12);
static_assert(sizeof(StartOps) == 112 && alignof(StartOps) == 8);
static_assert(offsetof(StartOps, now) == 0 && offsetof(StartOps, delay) == 8);
static_assert(offsetof(StartOps, failed) == 16 && offsetof(StartOps, report) == 24);
static_assert(offsetof(StartOps, high_capacity) == 32 && offsetof(StartOps, switch_voltage) == 40);
static_assert(offsetof(StartOps, voltage_ready) == 48 && offsetof(StartOps, time_left) == 56);
static_assert(offsetof(StartOps, cid) == 64 && offsetof(StartOps, rca) == 72);
static_assert(offsetof(StartOps, capacity) == 80 && offsetof(StartOps, wide) == 88);
static_assert(offsetof(StartOps, scr) == 96 && offsetof(StartOps, speed) == 104);

extern "C" Identification pectin_sdhci_identify(const StartOps *, const bus::Tuner *, bool) noexcept;

} // namespace pectin::sdhci
