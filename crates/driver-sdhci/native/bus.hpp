#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci::bus {

enum Mode : uint8_t { high_speed = 1, sdr50 = 2, sdr104 = 3, ddr50 = 4 };

extern "C" unsigned pectin_sdhci_limit(uint8_t) noexcept;
extern "C" uint16_t pectin_sdhci_host_control(uint16_t, Mode) noexcept;
extern "C" unsigned pectin_sdhci_slower(unsigned) noexcept;

struct Capabilities {
    uint8_t access, current;
    unsigned limit() const { return pectin_sdhci_limit(current); }
};

inline uint16_t host_control(uint16_t old, Mode mode) { return pectin_sdhci_host_control(old, mode); }
inline unsigned slower(unsigned mhz) { return pectin_sdhci_slower(mhz); }

struct Health {
    uint64_t commands, failures;
    void record(bool ok);
    bool too_fast() const;
};

extern "C" Health pectin_sdhci_record(Health, bool) noexcept;
extern "C" bool pectin_sdhci_too_fast(Health) noexcept;

inline void Health::record(bool ok) { *this = pectin_sdhci_record(*this, ok); }
inline bool Health::too_fast() const { return pectin_sdhci_too_fast(*this); }

struct Selection {
    const char *name;
    unsigned mhz;
};

struct Card {
    void *context;
    Capabilities (*capabilities)(void *) noexcept;
    bool (*time_left)(void *, const char *) noexcept;
    bool (*select)(void *, Mode, unsigned) noexcept;
    void (*control)(void *, Mode) noexcept;
    void (*high_speed)(void *) noexcept;
    bool (*clock)(void *, unsigned) noexcept;
    bool (*verify)(void *) noexcept;
    bool (*tune_and_verify)(void *, Mode, unsigned) noexcept;
};

static_assert(sizeof(Capabilities) == 2 && alignof(Capabilities) == 1);
static_assert(offsetof(Capabilities, access) == 0 && offsetof(Capabilities, current) == 1);
static_assert(sizeof(Health) == 16 && alignof(Health) == 8);
static_assert(offsetof(Health, commands) == 0 && offsetof(Health, failures) == 8);
static_assert(sizeof(Selection) == 16 && alignof(Selection) == 8);
static_assert(offsetof(Selection, name) == 0 && offsetof(Selection, mhz) == 8);
static_assert(sizeof(Card) == 72 && alignof(Card) == 8);
static_assert(offsetof(Card, context) == 0 && offsetof(Card, capabilities) == 8);
static_assert(offsetof(Card, time_left) == 16 && offsetof(Card, select) == 24);
static_assert(offsetof(Card, control) == 32 && offsetof(Card, high_speed) == 40);
static_assert(offsetof(Card, clock) == 48 && offsetof(Card, verify) == 56);
static_assert(offsetof(Card, tune_and_verify) == 64);

extern "C" Selection pectin_sdhci_negotiate(const Card *, bool, int) noexcept;

// CardBus and its register mapping stay live throughout the synchronous negotiation.
template<class Port>
Selection negotiate(Port &card, bool low_voltage, int requested) {
    const Card callbacks{
        &card,
        [](void *p) noexcept { return static_cast<Port *>(p)->capabilities(); },
        [](void *p, const char *stage) noexcept { return static_cast<Port *>(p)->time_left(stage); },
        [](void *p, Mode mode, unsigned limit) noexcept { return static_cast<Port *>(p)->select(mode, limit); },
        [](void *p, Mode mode) noexcept { static_cast<Port *>(p)->control(mode); },
        [](void *p) noexcept { static_cast<Port *>(p)->high_speed(); },
        [](void *p, unsigned mhz) noexcept { return static_cast<Port *>(p)->clock(mhz); },
        [](void *p) noexcept { return static_cast<Port *>(p)->verify(); },
        [](void *p, Mode mode, unsigned limit) noexcept {
            return static_cast<Port *>(p)->tune_and_verify(mode, limit);
        },
    };
    return pectin_sdhci_negotiate(&callbacks, low_voltage, requested);
}

} // namespace pectin::sdhci::bus
