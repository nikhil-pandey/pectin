#pragma once
#include "fan_rp1.hpp"
#include "cooling.hpp"
#include <stddef.h>

namespace pectin { struct IoPages; }
namespace pectin::fan {

// The driver owns the records. Rust borrows them only for the duration of a
// call. Initialize once before publication and serialize updates under the lock.
enum class Condition : uint32_t { Unobserved, Stopped, Starting, Running, MissingFeedback, Emergency };
struct Controller;

struct PollSample {
    uint32_t temp, rpm;
    bool temp_ok, pwm_ok, initial;
};

struct PollState {
    uint32_t filtered{}, current{}, applied_duty{};
    bool odd_tick{};
};

struct Board {
    uint64_t base, page_mask;
    bool has_lock;
};
struct Program {
    uint32_t period_ms;
    bool pwm, tach;
};
struct Drive {
    uint32_t ticks;
    bool write, stats;
};

extern "C" {
// Startup and any launch failure precede access by the worker and clients.
// Callbacks borrow only the native lock slot, platform services and MMIO.
Program pectin_fan_start(Controller *, const Config *, uint32_t mode,
                         Board (*open)(const char *, bool) noexcept,
                         bool (*connect)(const IoPages *, const IoPages *, const IoPages *, uint32_t, uint32_t) noexcept,
                         void (*full)() noexcept,
                         uint32_t (*probe)(const IoPages *, const IoPages *, uint32_t, uint32_t, uint32_t) noexcept) noexcept;
void pectin_fan_worker_failed(Controller *, Program *) noexcept;
Result pectin_fan_request(Controller *, uintptr_t client, bool mode, uint32_t value, bool privileged) noexcept;
void pectin_fan_release(Controller *, uintptr_t client) noexcept;
Drive pectin_fan_poll(PollState *, Controller *, const Config *, PollSample) noexcept;
// Publish a private snapshot after dropping the lock.
void pectin_fan_publish(const Controller *, void *platform,
                        bool (*flag)(void *, const char *, bool),
                        bool (*text)(void *, const char *, const char *),
                        bool (*number)(void *, const char *, uint64_t, unsigned int)) noexcept;
}

struct Trips {
    bool raised[4]{};
};

struct Point { uint32_t duty, rpm; };
struct Range {
    Point low{}, high{};
};

struct Controller {
    Telemetry state{};
    Trips policy{};
    Range range{};
    Condition condition{};
    uintptr_t owner{};
    uint32_t floor{}, boost{}, lower{}, upper{}, missed{}, zero_ticks{}, stable{}, previous{};
    bool hot{}, seen{};

    void release(void *client) noexcept {
        pectin_fan_release(this, reinterpret_cast<uintptr_t>(client));
    }
    Result request(void *client, bool mode, uint32_t value, bool privileged) noexcept {
        return pectin_fan_request(this, reinterpret_cast<uintptr_t>(client), mode, value, privileged);
    }
};

// Keep these checks paired with src/fan.rs on hosts and the kernel target.
static_assert(sizeof(Step) == 12 && sizeof(Config) == 64);
static_assert(offsetof(Config, steps) == 4 && offsetof(Config, critical) == 60);
static_assert(sizeof(Telemetry) == 24 && offsetof(Telemetry, manual) == 20);
static_assert(sizeof(Trips) == 4 && sizeof(Range) == 16);
static_assert(sizeof(Controller) == 96 && alignof(Controller) == 8);
static_assert(offsetof(Controller, policy) == 24 && offsetof(Controller, range) == 28);
static_assert(offsetof(Controller, condition) == 44 && offsetof(Controller, owner) == 48);
static_assert(offsetof(Controller, floor) == 56 && offsetof(Controller, hot) == 88);
static_assert(sizeof(PollSample) == 12 && alignof(PollSample) == 4);
static_assert(offsetof(PollSample, temp) == 0 && offsetof(PollSample, rpm) == 4);
static_assert(offsetof(PollSample, temp_ok) == 8 && offsetof(PollSample, pwm_ok) == 9);
static_assert(offsetof(PollSample, initial) == 10);
static_assert(sizeof(PollState) == 16 && alignof(PollState) == 4);
static_assert(offsetof(PollState, filtered) == 0 && offsetof(PollState, current) == 4);
static_assert(offsetof(PollState, applied_duty) == 8 && offsetof(PollState, odd_tick) == 12);
static_assert(sizeof(Board) == 24 && alignof(Board) == 8 && offsetof(Board, base) == 0 &&
              offsetof(Board, page_mask) == 8 && offsetof(Board, has_lock) == 16);
static_assert(sizeof(Program) == 8 && alignof(Program) == 4 && offsetof(Program, period_ms) == 0 &&
              offsetof(Program, pwm) == 4 && offsetof(Program, tach) == 5);
static_assert(sizeof(Drive) == 8 && alignof(Drive) == 4 && offsetof(Drive, ticks) == 0 &&
              offsetof(Drive, write) == 4 && offsetof(Drive, stats) == 5);
static_assert(sizeof(Result) == 4 && int(Result::Success) == 0 && int(Result::Busy) == 1 &&
              int(Result::Invalid) == 2 && int(Result::Unavailable) == 3 && int(Result::Denied) == 4);
static_assert(unsigned(Condition::Unobserved) == 0 && unsigned(Condition::Stopped) == 1 &&
              unsigned(Condition::Starting) == 2 && unsigned(Condition::Running) == 3 &&
              unsigned(Condition::MissingFeedback) == 4 && unsigned(Condition::Emergency) == 5);

} // namespace pectin::fan
