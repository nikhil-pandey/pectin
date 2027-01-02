#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin {
struct IoPages;
struct IOSimpleLock;
namespace aon_gpio { struct Bank; }
}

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
// Startup initializes the shared lock before mapping the bank. The bank
// and program remain live through all SD requests and the worker lifetime.
bool pectin_led_start(Config, const aon_gpio::Bank *, IOSimpleLock *(*)(), uint64_t physical, uint64_t page_mask,
                      bool (*map)(const IoPages *, size_t) noexcept, Program *) noexcept;
void pectin_led_blink(Program, const aon_gpio::Bank *, Load (*load)() noexcept, void (*sleep)(uint32_t) noexcept) noexcept;
}

} // namespace pectin::led
