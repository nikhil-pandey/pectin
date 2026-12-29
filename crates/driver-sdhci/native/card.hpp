#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci {

struct CardKey {
    uint32_t cid[4];
    uint64_t blocks;
};

enum class CardDetect : uint8_t { Absent, Present, Unknown };

struct Detection {
    CardDetect gpio, observed, effective;
};

static_assert(sizeof(CardDetect) == 1);
static_assert(sizeof(Detection) == 3 && alignof(Detection) == 1);
static_assert(offsetof(Detection, gpio) == 0 && offsetof(Detection, observed) == 1);
static_assert(offsetof(Detection, effective) == 2);
static_assert(sizeof(CardKey) == 24 && alignof(CardKey) == 8);
static_assert(offsetof(CardKey, cid) == 0 && offsetof(CardKey, blocks) == 16);

extern "C" Detection pectin_sdhci_detect(bool input, bool any_high, bool all_high, bool pulled_up,
                                        uint32_t present_state, bool enabled) noexcept;
} // namespace pectin::sdhci
