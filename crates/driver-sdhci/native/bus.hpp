#pragma once
#include <stddef.h>
#include <stdint.h>
#include "command.hpp"

namespace pectin { struct IoMapping; }

namespace pectin::sdhci {
struct RetryOps;
struct StartOps;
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
    const IoMapping *registers;
    uint64_t (*deadline)(void *, uint64_t) noexcept;
    bool (*expired)(void *, uint64_t) noexcept;
};

struct Card {
    void *context;
    const Tuner *tuner;
    void (*log_capabilities)(void *, Capabilities) noexcept;
    bool (*time_left)(void *, const char *) noexcept;
    uint32_t (*prepare_clock)(void *) noexcept;
    bool (*start_clock)(void *, uint32_t, uint32_t) noexcept;
    const RetryOps *retry;
    uint64_t (*blocks)(void *) noexcept;
    uint8_t *(*bounce)(void *) noexcept;
    const uint8_t *(*snapshot)(void *, uint32_t) noexcept;
    bool (*matches)(void *, const uint8_t *, uint32_t) noexcept;
    void (*log_tuning)(void *, Mode, unsigned, Tuning, bool) noexcept;
    const StartOps *start;
};

static_assert(sizeof(Capabilities) == 2 && alignof(Capabilities) == 1);
static_assert(offsetof(Capabilities, access) == 0 && offsetof(Capabilities, current) == 1);
static_assert(sizeof(Health) == 16 && alignof(Health) == 8);
static_assert(offsetof(Health, commands) == 0 && offsetof(Health, failures) == 8);
static_assert(sizeof(Selection) == 16 && alignof(Selection) == 8);
static_assert(offsetof(Selection, name) == 0 && offsetof(Selection, mhz) == 8);
static_assert(sizeof(Tuning) == 8 && alignof(Tuning) == 4);
static_assert(offsetof(Tuning, loops) == 0 && offsetof(Tuning, tuned) == 4);
static_assert(sizeof(Tuner) == 40 && alignof(Tuner) == 8);
static_assert(offsetof(Tuner, context) == 0 && offsetof(Tuner, commands) == 8);
static_assert(offsetof(Tuner, registers) == 16);
static_assert(offsetof(Tuner, deadline) == 24 && offsetof(Tuner, expired) == 32);
static_assert(sizeof(Card) == 104 && alignof(Card) == 8);
static_assert(offsetof(Card, context) == 0 && offsetof(Card, tuner) == 8);
static_assert(offsetof(Card, log_capabilities) == 16 && offsetof(Card, time_left) == 24);
static_assert(offsetof(Card, prepare_clock) == 32 && offsetof(Card, start_clock) == 40);
static_assert(offsetof(Card, retry) == 48 && offsetof(Card, blocks) == 56);
static_assert(offsetof(Card, bounce) == 64 && offsetof(Card, snapshot) == 72);
static_assert(offsetof(Card, matches) == 80 && offsetof(Card, log_tuning) == 88);
static_assert(offsetof(Card, start) == 96);

template<class Port>
constexpr Tuner make_tuner(Port &port, const command::Callbacks &commands, const IoMapping &registers) {
    return {
        &port, &commands, &registers,
        [](void *p, uint64_t us) noexcept { return static_cast<Port *>(p)->deadline(us); },
        [](void *p, uint64_t end) noexcept { return static_cast<Port *>(p)->expired(end); },
    };
}

// The slot retains the immutable tables through initialization and any
// nested verification. Each command and transfer owns its own response.
template<class Port>
constexpr Card make_card(Port &card, const Tuner &tuner, const RetryOps &retry, const StartOps &start) {
    return {
        &card, &tuner,
        [](void *p, Capabilities caps) noexcept { static_cast<Port *>(p)->log_capabilities(caps); },
        [](void *p, const char *stage) noexcept { return static_cast<Port *>(p)->time_left(stage); },
        [](void *p) noexcept { return static_cast<Port *>(p)->prepare_clock(); },
        [](void *p, uint32_t hz, uint32_t control) noexcept {
            return static_cast<Port *>(p)->start_clock(hz, control);
        },
        &retry,
        [](void *p) noexcept { return static_cast<Port *>(p)->blocks(); },
        [](void *p) noexcept { return static_cast<Port *>(p)->bounce(); },
        [](void *p, uint32_t bytes) noexcept { return static_cast<Port *>(p)->snapshot(bytes); },
        [](void *p, const uint8_t *saved, uint32_t bytes) noexcept {
            return static_cast<Port *>(p)->matches(saved, bytes);
        },
        [](void *p, Mode mode, unsigned limit, Tuning result, bool verified) noexcept {
            static_cast<Port *>(p)->log_tuning(mode, limit, result, verified);
        },
        &start,
    };
}

} // namespace pectin::sdhci::bus
