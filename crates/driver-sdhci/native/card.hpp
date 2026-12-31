#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci {

namespace bus { struct Card; }

enum class Hotplug : uint8_t { Wait, Publish, Failed, Remove, ClearFailure };
struct SlotOps {
    bool (*present)() noexcept;
    bool (*absent)() noexcept;
    void (*sleep_ms)(uint32_t) noexcept;
    void (*announce)(bool retry) noexcept;
    void (*lock)() noexcept;
    void (*unlock)(bool online) noexcept;
};

static_assert(sizeof(SlotOps) == 48 && alignof(SlotOps) == 8);
static_assert(offsetof(SlotOps, present) == 0 && offsetof(SlotOps, absent) == 8);
static_assert(offsetof(SlotOps, sleep_ms) == 16 && offsetof(SlotOps, announce) == 24);
static_assert(offsetof(SlotOps, lock) == 32 && offsetof(SlotOps, unlock) == 40);

extern "C" Hotplug pectin_sdhci_hotplug(const SlotOps *, const bus::Card *, bool card_in, bool failed_insert) noexcept;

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
