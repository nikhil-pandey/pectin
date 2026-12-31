#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox::property { struct Channel; }

namespace pectin::pmic {

inline constexpr size_t kRailCount = 14;
struct Rail {
    const char *name; // Static label, or null if both channels were missing.
    uint64_t power;
    uint32_t uv, ua;
    bool voltage, current, paired;
};
static_assert(sizeof(Rail) == 32 && alignof(Rail) == 8);
static_assert(offsetof(Rail, name) == 0 && offsetof(Rail, power) == 8);
static_assert(offsetof(Rail, uv) == 16 && offsetof(Rail, ua) == 20);
static_assert(offsetof(Rail, voltage) == 24 && offsetof(Rail, current) == 25 && offsetof(Rail, paired) == 26);

// The logger receives the firmware status before any rail parsing.
extern "C" void pectin_pmic_sample(const mbox::property::Channel *, char text[1024],
                                  Rail out[kRailCount], uint64_t start,
                                  void (*report)(uint64_t, uint32_t) noexcept) noexcept;

}  // namespace pectin::pmic
