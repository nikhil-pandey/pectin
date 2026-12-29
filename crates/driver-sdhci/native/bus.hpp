#pragma once
#include <stddef.h>
#include <stdint.h>
#include "command.hpp"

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
    uint16_t (*read_control2)(void *) noexcept;
    void (*write_control2)(void *, uint16_t) noexcept;
    uint64_t (*deadline)(void *, uint64_t) noexcept;
    bool (*expired)(void *, uint64_t) noexcept;
};

struct Card {
    void *context;
    const Tuner *tuner;
    void (*log_capabilities)(void *, Capabilities) noexcept;
    bool (*time_left)(void *, const char *) noexcept;
    uint32_t (*read_control1)(void *) noexcept;
    void (*write_control1)(void *, uint32_t) noexcept;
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
static_assert(sizeof(Tuner) == 48 && alignof(Tuner) == 8);
static_assert(offsetof(Tuner, context) == 0 && offsetof(Tuner, commands) == 8);
static_assert(offsetof(Tuner, read_control2) == 16 && offsetof(Tuner, write_control2) == 24);
static_assert(offsetof(Tuner, deadline) == 32 && offsetof(Tuner, expired) == 40);
static_assert(sizeof(Card) == 120 && alignof(Card) == 8);
static_assert(offsetof(Card, context) == 0 && offsetof(Card, tuner) == 8);
static_assert(offsetof(Card, log_capabilities) == 16 && offsetof(Card, time_left) == 24);
static_assert(offsetof(Card, read_control1) == 32 && offsetof(Card, write_control1) == 40);
static_assert(offsetof(Card, prepare_clock) == 48 && offsetof(Card, start_clock) == 56);
static_assert(offsetof(Card, retry) == 64 && offsetof(Card, blocks) == 72);
static_assert(offsetof(Card, bounce) == 80 && offsetof(Card, snapshot) == 88);
static_assert(offsetof(Card, matches) == 96 && offsetof(Card, log_tuning) == 104);
static_assert(offsetof(Card, start) == 112);

template<class Port>
constexpr Tuner make_tuner(Port &port, const command::Callbacks &commands) {
    return {
        &port, &commands,
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control2(); },
        [](void *p, uint16_t value) noexcept { static_cast<Port *>(p)->write_control2(value); },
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
        [](void *p) noexcept { return static_cast<Port *>(p)->read_control1(); },
        [](void *p, uint32_t value) noexcept { static_cast<Port *>(p)->write_control1(value); },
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
