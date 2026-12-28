#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox::clock_policy {

struct Rates {
    uint32_t arm, v3d;
};

struct Range {
    uint32_t low, high;
    uint32_t from_mhz(uint32_t mhz) const noexcept;
};

static_assert(sizeof(Range) == 8 && alignof(Range) == 4);
static_assert(offsetof(Range, low) == 0 && offsetof(Range, high) == 4);
static_assert(sizeof(Rates) == 8 && alignof(Rates) == 4);
static_assert(offsetof(Rates, arm) == 0 && offsetof(Rates, v3d) == 4);

extern "C" {
uint32_t pectin_mailbox_mhz(Range, uint32_t mhz) noexcept;
Rates pectin_mailbox_requested(Range arm, Range v3d, Rates current, Rates mhz, bool boot) noexcept;
Rates pectin_mailbox_rates(Rates requested, bool hot, bool governed, bool arm, bool v3d) noexcept;
bool pectin_mailbox_throttled(bool hot, uint32_t milli_c) noexcept;
}

inline uint32_t Range::from_mhz(uint32_t mhz) const noexcept {
    return pectin_mailbox_mhz(*this, mhz);
}

struct Policy {
    Range arm, v3d;
    Rates requested;

    void start(Rates mhz) noexcept {
        requested = pectin_mailbox_requested(arm, v3d, {}, mhz, true);
    }

    void update(Rates mhz) noexcept {
        requested = pectin_mailbox_requested(arm, v3d, requested, mhz, false);
    }

    Rates limits(bool hot) const noexcept {
        return writes(hot, false, true, true);
    }

    static bool throttled(bool hot, uint32_t milli_c) noexcept {
        return pectin_mailbox_throttled(hot, milli_c);
    }

    Rates writes(bool hot, bool governed, bool change_arm, bool change_v3d) const noexcept {
        return pectin_mailbox_rates(requested, hot, governed, change_arm, change_v3d);
    }
};

} // namespace pectin::mbox::clock_policy
