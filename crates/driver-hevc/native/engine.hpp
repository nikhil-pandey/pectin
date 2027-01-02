#pragma once
#include "hevc_bus.hpp"

namespace pectin::hevc::engine {
struct Health {
    bool suitable, healthy;
};

static_assert(sizeof(Health) == 2 && alignof(Health) == 1);
static_assert(offsetof(Health, suitable) == 0 && offsetof(Health, healthy) == 1);
extern "C" Health pectin_hevc_telemetry(uint32_t revision, uint32_t millicelsius, uint32_t throttled) noexcept;

// The singleton engine retains the mapping throughout the synchronous poll.
// Only the register selected by the caller may be read.
extern "C" bool pectin_hevc_flush(hw::bus::Reg reg, uint32_t request, uint32_t busy, uint32_t expected,
                                  decltype(&hw::bus::read), decltype(&hw::bus::usec)) noexcept;

struct Interrupt {
    uint32_t wanted;
    bool triggered, pending, broken;
    uint32_t value;
};
static_assert(sizeof(Interrupt) == 12 && alignof(Interrupt) == 4);
static_assert(offsetof(Interrupt, wanted) == 0 && offsetof(Interrupt, triggered) == 4);
static_assert(offsetof(Interrupt, pending) == 5 && offsetof(Interrupt, broken) == 6);
static_assert(offsetof(Interrupt, value) == 8);

struct InterruptBus {
    uint32_t (*read)() noexcept;
    void (*write)(uint32_t) noexcept;
    void (*sampleEntropy)() noexcept;
};
static_assert(sizeof(InterruptBus) == 24 && alignof(InterruptBus) == 8);
static_assert(offsetof(InterruptBus, read) == 0 && offsetof(InterruptBus, write) == 8);
static_assert(offsetof(InterruptBus, sampleEntropy) == 16);

extern "C" bool pectin_hevc_irq_initialize(const InterruptBus *) noexcept;
extern "C" bool pectin_hevc_irq_arm(Interrupt *, const InterruptBus *, uint32_t wanted) noexcept;
extern "C" void pectin_hevc_irq_acknowledge(Interrupt *, const InterruptBus *, bool ownSource) noexcept;
extern "C" bool pectin_hevc_irq_finish(Interrupt *, const InterruptBus *, uint32_t wanted) noexcept;
} // namespace pectin::hevc::engine
