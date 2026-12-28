#pragma once
#include "fan_rp1.hpp"
#include "cooling.hpp"
#include "clock_policy.hpp"
#include <stddef.h>

namespace pectin::fan {

// The driver owns the records. Rust borrows them only for the duration of a
// call. Initialize once before publication and serialize updates under the lock.
enum class Condition : uint32_t { Unobserved, Stopped, Starting, Running, MissingFeedback, Emergency };
struct Trips;
struct Range;
struct Controller;

struct PollSample {
    uint32_t temp, rpm;
    bool temp_ok, pwm_ok, initial;
};

struct PollState {
    uint32_t filtered{}, current{}, applied_duty{};
};

extern "C" {
uint32_t pectin_fan_pwm_ticks(uint32_t period_ns, uint32_t level) noexcept;
uint32_t pectin_fan_trips_update(Trips *, const Config *, uint32_t temp) noexcept;
bool pectin_fan_range_ready(const Range *) noexcept;
Result pectin_fan_request(Controller *, uintptr_t client, bool mode, uint32_t value, bool privileged) noexcept;
void pectin_fan_release(Controller *, uintptr_t client) noexcept;
void pectin_fan_emergency(Controller *, Condition reason) noexcept;
void pectin_fan_sample(Controller *, const Config *, uint32_t temp, uint32_t rpm, bool throttled) noexcept;
uint32_t pectin_fan_filter(uint32_t *filtered, uint32_t raw, uint32_t critical) noexcept;
uint32_t pectin_fan_slew(uint32_t current, uint32_t target, bool snap) noexcept;
bool pectin_fan_poll(PollState *, Controller *, const Config *, PollSample) noexcept;
}

inline uint32_t pwm_ticks(uint32_t period_ns, uint32_t level) noexcept {
    return pectin_fan_pwm_ticks(period_ns, level);
}

struct Trips {
    bool raised[4]{};
    uint32_t update(const Config &config, uint32_t temp) noexcept {
        return pectin_fan_trips_update(this, &config, temp);
    }
};

struct Point { uint32_t duty, rpm; };
struct Range {
    Point low{}, high{};
    bool ready() const noexcept { return pectin_fan_range_ready(this); }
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
    void emergency(Condition reason) noexcept { pectin_fan_emergency(this, reason); }
    void sample(const Config &config, uint32_t temp, uint32_t rpm) noexcept {
        const bool throttled = mbox::clock_policy::Policy::throttled(hot, temp);
        pectin_fan_sample(this, &config, temp, rpm, throttled);
    }
};

struct TempFilter {
    uint32_t filtered{};
    uint32_t update(uint32_t raw, uint32_t critical = 85000u) noexcept {
        return pectin_fan_filter(&filtered, raw, critical);
    }
};

struct SlewLimiter {
    uint32_t current{};
    uint32_t step(uint32_t target, bool snap = false) noexcept {
        current = pectin_fan_slew(current, target, snap);
        return current;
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
static_assert(sizeof(PollState) == 12 && alignof(PollState) == 4);
static_assert(offsetof(PollState, filtered) == 0 && offsetof(PollState, current) == 4);
static_assert(offsetof(PollState, applied_duty) == 8);
static_assert(sizeof(Result) == 4 && int(Result::Success) == 0 && int(Result::Busy) == 1 &&
              int(Result::Invalid) == 2 && int(Result::Unavailable) == 3 && int(Result::Denied) == 4);
static_assert(unsigned(Condition::Unobserved) == 0 && unsigned(Condition::Stopped) == 1 &&
              unsigned(Condition::Starting) == 2 && unsigned(Condition::Running) == 3 &&
              unsigned(Condition::MissingFeedback) == 4 && unsigned(Condition::Emergency) == 5);

} // namespace pectin::fan
