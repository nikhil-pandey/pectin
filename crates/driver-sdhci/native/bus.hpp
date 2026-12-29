#pragma once
#include <stddef.h>
#include <stdint.h>
#include "command.hpp"

namespace pectin::sdhci {
struct RetryOps;
}

namespace pectin::sdhci::bus {

enum Mode : uint8_t { high_speed = 1, sdr50 = 2, sdr104 = 3, ddr50 = 4 };

struct Capabilities {
    uint8_t access, current;
};

struct Health {
    uint64_t commands, failures;
};

struct Selection {
    const char *name;
    unsigned mhz;
};

struct Tuning {
    uint32_t loops;
    bool tuned;
};

struct Tuner {
    void *context;
    const command::Callbacks *commands;
    uint16_t (*read_control2)(void *) noexcept;
    void (*write_control2)(void *, uint16_t) noexcept;
    uint64_t (*deadline)(void *, uint64_t) noexcept;
    bool (*expired)(void *, uint64_t) noexcept;
};

struct Card {
    void *context;
    const Tuner *tuner;
    const uint8_t (*status)[64];
    void (*log_capabilities)(void *, Capabilities) noexcept;
    bool (*time_left)(void *, const char *) noexcept;
    uint32_t (*read_control1)(void *) noexcept;
    void (*write_control1)(void *, uint32_t) noexcept;
    uint32_t (*prepare_clock)(void *) noexcept;
    bool (*start_clock)(void *, uint32_t, uint32_t) noexcept;
    const RetryOps *retry;
    uint64_t (*blocks)(void *) noexcept;
    void *(*reader)(void *, uint32_t) noexcept;
    void (*snapshot)(void *, uint32_t) noexcept;
    bool (*matches)(void *, uint32_t) noexcept;
    void (*log_tuning)(void *, Mode, unsigned, Tuning, bool) noexcept;
};

static_assert(sizeof(Capabilities) == 2 && alignof(Capabilities) == 1);
static_assert(offsetof(Capabilities, access) == 0 && offsetof(Capabilities, current) == 1);
static_assert(sizeof(Health) == 16 && alignof(Health) == 8);
static_assert(offsetof(Health, commands) == 0 && offsetof(Health, failures) == 8);
static_assert(sizeof(Selection) == 16 && alignof(Selection) == 8);
static_assert(offsetof(Selection, name) == 0 && offsetof(Selection, mhz) == 8);
static_assert(sizeof(Tuning) == 8 && alignof(Tuning) == 4);
static_assert(offsetof(Tuning, loops) == 0 && offsetof(Tuning, tuned) == 4);
static_assert(sizeof(Tuner) == 48 && alignof(Tuner) == 8);
static_assert(offsetof(Tuner, context) == 0 && offsetof(Tuner, commands) == 8);
static_assert(offsetof(Tuner, read_control2) == 16 && offsetof(Tuner, write_control2) == 24);
static_assert(offsetof(Tuner, deadline) == 32 && offsetof(Tuner, expired) == 40);
static_assert(sizeof(Card) == 120 && alignof(Card) == 8);
static_assert(offsetof(Card, context) == 0 && offsetof(Card, tuner) == 8);
static_assert(offsetof(Card, status) == 16 && offsetof(Card, log_capabilities) == 24);
static_assert(offsetof(Card, time_left) == 32 && offsetof(Card, read_control1) == 40);
static_assert(offsetof(Card, write_control1) == 48 && offsetof(Card, prepare_clock) == 56);
static_assert(offsetof(Card, start_clock) == 64 && offsetof(Card, retry) == 72);
static_assert(offsetof(Card, blocks) == 80 && offsetof(Card, reader) == 88);
static_assert(offsetof(Card, snapshot) == 96 && offsetof(Card, matches) == 104);
static_assert(offsetof(Card, log_tuning) == 112);

extern "C" Selection pectin_sdhci_negotiate(const Card *, bool, int, unsigned) noexcept;

template<class Port>
Tuner make_tuner(Port &port, const command::Callbacks &commands) {
    return {
        &port, &commands,
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control2(); },
        [](void *p, uint16_t value) noexcept { static_cast<Port *>(p)->write_control2(value); },
        [](void *p, uint64_t us) noexcept { return static_cast<Port *>(p)->deadline(us); },
        [](void *p, uint64_t end) noexcept { return static_cast<Port *>(p)->expired(end); },
    };
}

// CardBus and its register mapping stay live throughout the synchronous negotiation.
template<class Port>
Selection negotiate(Port &card, bool low_voltage, int requested, unsigned speed_limit = 0) {
    uint8_t status[64]{};
    uint32_t reply[4]; // A failed verification read can issue CMD12.
    command::Exchange<Port, Port> state{card, card, reply, status, sizeof status};
    const auto commands = command::callbacks(state);
    const auto tuner = make_tuner(card, commands);
    const Card callbacks{
        &card, &tuner, &status,
        [](void *p, Capabilities caps) noexcept { static_cast<Port *>(p)->log_capabilities(caps); },
        [](void *p, const char *stage) noexcept { return static_cast<Port *>(p)->time_left(stage); },
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control1(); },
        [](void *p, uint32_t value) noexcept { static_cast<Port *>(p)->write_control1(value); },
        [](void *p) noexcept { return static_cast<Port *>(p)->prepare_clock(); },
        [](void *p, uint32_t hz, uint32_t control) noexcept {
            return static_cast<Port *>(p)->start_clock(hz, control);
        },
        &card.retry_ops(),
        [](void *p) noexcept { return static_cast<Port *>(p)->blocks(); },
        [](void *p, uint32_t count) noexcept -> void * { return static_cast<Port *>(p)->reader(count); },
        [](void *p, uint32_t bytes) noexcept { static_cast<Port *>(p)->snapshot(bytes); },
        [](void *p, uint32_t bytes) noexcept { return static_cast<Port *>(p)->matches(bytes); },
        [](void *p, Mode mode, unsigned limit, Tuning result, bool verified) noexcept {
            static_cast<Port *>(p)->log_tuning(mode, limit, result, verified);
        },
    };
    return pectin_sdhci_negotiate(&callbacks, low_voltage, requested, speed_limit);
}

} // namespace pectin::sdhci::bus
