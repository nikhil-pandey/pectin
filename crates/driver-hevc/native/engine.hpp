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
} // namespace pectin::hevc::engine
