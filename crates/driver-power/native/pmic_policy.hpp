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

#ifdef PECTIN_RUST_POWER
// The existing host workload also exercises individual channels by name.
struct Reading {
    uint32_t uv, ua;
    bool voltage, current;

    bool paired() const noexcept;
    uint64_t microwatts() const noexcept;
};

static_assert(sizeof(Reading) == 12 && alignof(Reading) == 4);
static_assert(offsetof(Reading, uv) == 0 && offsetof(Reading, ua) == 4);
static_assert(offsetof(Reading, voltage) == 8 && offsetof(Reading, current) == 9);

extern "C" {
Reading pectin_pmic_read(const char *text, size_t text_len, const char *rail, size_t rail_len) noexcept;
bool pectin_pmic_paired(Reading) noexcept;
uint64_t pectin_pmic_microwatts(Reading) noexcept;
}

inline bool Reading::paired() const noexcept { return pectin_pmic_paired(*this); }
inline uint64_t Reading::microwatts() const noexcept { return pectin_pmic_microwatts(*this); }

inline Reading read(const char *text, const char *rail) noexcept {
    return pectin_pmic_read(text, byte_count(text), rail, byte_count(rail));
}
#endif

}  // namespace pectin::pmic
