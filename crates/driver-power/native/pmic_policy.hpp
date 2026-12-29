#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::pmic {

// gencmd terminates the mailbox string. A missing sample is a null pointer.
inline size_t byte_count(const char *text) noexcept {
    size_t length = 0;
    while (text && text[length]) ++length;
    return length;
}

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

extern "C" void pectin_pmic_sample(const char *text, size_t len, Rail out[kRailCount]) noexcept;

inline void sample(const char *text, Rail (&out)[kRailCount]) noexcept {
    pectin_pmic_sample(text, byte_count(text), out);
}

}  // namespace pectin::pmic
