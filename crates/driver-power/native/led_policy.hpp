#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::led {

// The firmware reflects act_led_trigger, act_led_activelow and act_led_gpio
// in the ACT node. Boot discovery shares this record with the LED driver.
enum class Trigger : uint8_t { none, on, sd, heartbeat, timer, other };
enum class Start : uint8_t { off, on, keep };

struct Config {
    bool valid, active_low;
    uint8_t pin;
    Trigger trigger;
    Start start;
};

enum class Action : uint8_t { input, ready, sd, timer, heartbeat, unsupported };

struct Program {
    uint32_t mask;
    uint32_t levels[2]; // Physical bits for inactive and active requests.
    Action action;
};

struct Load {
    uint32_t average;
    int64_t scale;
};

using Write = void (*)(uint32_t mask, uint32_t bits) noexcept;

static_assert(sizeof(Config) == 5 && alignof(Config) == 1);
static_assert(offsetof(Config, active_low) == 1 && offsetof(Config, pin) == 2);
static_assert(offsetof(Config, trigger) == 3 && offsetof(Config, start) == 4);
static_assert(unsigned(Trigger::none) == 0 && unsigned(Trigger::on) == 1 && unsigned(Trigger::sd) == 2 &&
              unsigned(Trigger::heartbeat) == 3 && unsigned(Trigger::timer) == 4 && unsigned(Trigger::other) == 5);
static_assert(unsigned(Start::off) == 0 && unsigned(Start::on) == 1 && unsigned(Start::keep) == 2);
static_assert(sizeof(Program) == 16 && alignof(Program) == 4);
static_assert(offsetof(Program, mask) == 0 && offsetof(Program, levels) == 4 && offsetof(Program, action) == 12);
static_assert(unsigned(Action::input) == 0 && unsigned(Action::ready) == 1 && unsigned(Action::sd) == 2 &&
              unsigned(Action::timer) == 3 && unsigned(Action::heartbeat) == 4 && unsigned(Action::unsupported) == 5);
static_assert(sizeof(Load) == 16 && alignof(Load) == 8);
static_assert(offsetof(Load, average) == 0 && offsetof(Load, scale) == 8);

extern "C" {
Config pectin_led_discover(firmware::Tree) noexcept;
// The bank is mapped before startup and outlives the worker. Only write
// takes the shared GPIO lock. Both entry points borrow callbacks on this thread.
Program pectin_led_start(Config, uint32_t direction, uint32_t (*read_data)() noexcept, Write) noexcept;
void pectin_led_blink(Program, Load (*load)() noexcept, Write, void (*sleep)(uint32_t) noexcept) noexcept;
}

} // namespace pectin::led
