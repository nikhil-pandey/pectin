#pragma once
#include "fan_rp1.hpp"
#include <stddef.h>

namespace pectin::smc {

enum class Action : uint32_t {
    Done, BadArgument, ReadSoc, ReadNvme, SetMode, SetTarget,
};

struct Decision {
    Action action;
    uint32_t value;
};

static_assert(sizeof(Decision) == 8 && alignof(Decision) == 4 && offsetof(Decision, value) == 4);
static_assert(unsigned(Action::Done) == 0 && unsigned(Action::BadArgument) == 1 &&
              unsigned(Action::ReadSoc) == 2 && unsigned(Action::ReadNvme) == 3 &&
              unsigned(Action::SetMode) == 4 && unsigned(Action::SetTarget) == 5);
static_assert(sizeof(fan::Telemetry) == 24 && alignof(fan::Telemetry) == 4);
static_assert(offsetof(fan::Telemetry, active) == 16 && offsetof(fan::Telemetry, manual) == 20);

extern "C" {
uint32_t pectin_smc_key_count(bool, const fan::Telemetry *) noexcept;
// Done returns the event level in value, or zero to suppress the event.
// ReadSoc and ReadNvme request a live driver call after Rust returns.
Decision pectin_smc_hid_temperature(uint32_t id, uint32_t (*cached)() noexcept) noexcept;
}

inline uint32_t active_key_count(bool nvme, const fan::Telemetry &fan) noexcept {
    return pectin_smc_key_count(nvme, &fan);
}

} // namespace pectin::smc
