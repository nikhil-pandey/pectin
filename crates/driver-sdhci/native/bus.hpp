#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci::bus {

enum Mode : uint8_t { high_speed = 1, sdr50 = 2, sdr104 = 3, ddr50 = 4 };

extern "C" unsigned pectin_sdhci_slower(unsigned) noexcept;

struct Capabilities {
    uint8_t access, current;
};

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
    uint16_t (*read_control2)(void *) noexcept;
    void (*write_control2)(void *, uint16_t) noexcept;
    uint32_t (*read_control1)(void *) noexcept;
    void (*write_control1)(void *, uint32_t) noexcept;
    uint32_t (*prepare_clock)(void *) noexcept;
    bool (*start_clock)(void *, uint32_t, uint32_t) noexcept;
    bool (*verify)(void *) noexcept;
    bool (*tune_and_verify)(void *, Mode, unsigned) noexcept;
};

static_assert(sizeof(Capabilities) == 2 && alignof(Capabilities) == 1);
static_assert(offsetof(Capabilities, access) == 0 && offsetof(Capabilities, current) == 1);
static_assert(sizeof(Health) == 16 && alignof(Health) == 8);
static_assert(offsetof(Health, commands) == 0 && offsetof(Health, failures) == 8);
static_assert(sizeof(Selection) == 16 && alignof(Selection) == 8);
static_assert(offsetof(Selection, name) == 0 && offsetof(Selection, mhz) == 8);
static_assert(sizeof(Card) == 96 && alignof(Card) == 8);
static_assert(offsetof(Card, context) == 0 && offsetof(Card, capabilities) == 8);
static_assert(offsetof(Card, time_left) == 16 && offsetof(Card, select) == 24);
static_assert(offsetof(Card, read_control2) == 32 && offsetof(Card, write_control2) == 40);
static_assert(offsetof(Card, read_control1) == 48 && offsetof(Card, write_control1) == 56);
static_assert(offsetof(Card, prepare_clock) == 64 && offsetof(Card, start_clock) == 72);
static_assert(offsetof(Card, verify) == 80 && offsetof(Card, tune_and_verify) == 88);

extern "C" Selection pectin_sdhci_negotiate(const Card *, bool, int, unsigned) noexcept;

// CardBus and its register mapping stay live throughout the synchronous negotiation.
template<class Port>
Selection negotiate(Port &card, bool low_voltage, int requested, unsigned speed_limit = 0) {
    const Card callbacks{
        &card,
        [](void *p) noexcept { return static_cast<Port *>(p)->capabilities(); },
        [](void *p, const char *stage) noexcept { return static_cast<Port *>(p)->time_left(stage); },
        [](void *p, Mode mode, unsigned limit) noexcept { return static_cast<Port *>(p)->select(mode, limit); },
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control2(); },
        [](void *p, uint16_t value) noexcept { static_cast<Port *>(p)->write_control2(value); },
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control1(); },
        [](void *p, uint32_t value) noexcept { static_cast<Port *>(p)->write_control1(value); },
        [](void *p) noexcept { return static_cast<Port *>(p)->prepare_clock(); },
        [](void *p, uint32_t hz, uint32_t control) noexcept {
            return static_cast<Port *>(p)->start_clock(hz, control);
        },
        [](void *p) noexcept { return static_cast<Port *>(p)->verify(); },
        [](void *p, Mode mode, unsigned limit) noexcept {
            return static_cast<Port *>(p)->tune_and_verify(mode, limit);
        },
    };
    return pectin_sdhci_negotiate(&callbacks, low_voltage, requested, speed_limit);
}

} // namespace pectin::sdhci::bus
