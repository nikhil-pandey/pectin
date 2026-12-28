#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::pmic {

// The mailbox publisher sizes its dictionary from this array and uses the names as keys.
inline constexpr const char *rails[] = {
    "VDD_CORE", "3V7_WL_SW", "3V3_SYS", "1V8_SYS", "DDR_VDD2", "DDR_VDDQ",
    "1V1_SYS", "0V8_SW", "3V3_DAC", "3V3_ADC", "0V8_AON", "HDMI", "EXT5V", "BATT"
};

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

// gencmd terminates the mailbox string. A missing sample is a null pointer.
inline size_t byte_count(const char *text) noexcept {
    size_t length = 0;
    while (text && text[length]) ++length;
    return length;
}

inline Reading read(const char *text, const char *rail) noexcept {
    return pectin_pmic_read(text, byte_count(text), rail, byte_count(rail));
}

}  // namespace pectin::pmic
