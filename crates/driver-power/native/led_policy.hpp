#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin {
struct IoPages;
namespace aon_gpio {
struct Bank;
struct Activity {
    const Bank *bank;
    uint32_t mask;
    uint32_t levels[2];
    bool heartbeat, follows_sd;
};
static_assert(sizeof(Activity) == 24 && alignof(Activity) == 8);
static_assert(offsetof(Activity, bank) == 0 && offsetof(Activity, mask) == 8);
static_assert(offsetof(Activity, levels) == 12 && offsetof(Activity, heartbeat) == 20);
static_assert(offsetof(Activity, follows_sd) == 21);
} // namespace aon_gpio
} // namespace pectin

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

enum class Startup : uint8_t { failed, input, running, unsupported };
struct Hardware {
    aon_gpio::Activity activity;
    bool (*map)(const IoPages *, size_t) noexcept;
};
static_assert(sizeof(Hardware) == 32 && alignof(Hardware) == 8);
static_assert(offsetof(Hardware, activity) == 0 && offsetof(Hardware, map) == 24);
extern Hardware hardware;

static_assert(sizeof(Config) == 5 && alignof(Config) == 1);
static_assert(offsetof(Config, active_low) == 1 && offsetof(Config, pin) == 2);
static_assert(offsetof(Config, trigger) == 3 && offsetof(Config, start) == 4);
static_assert(unsigned(Trigger::none) == 0 && unsigned(Trigger::on) == 1 && unsigned(Trigger::sd) == 2 &&
              unsigned(Trigger::heartbeat) == 3 && unsigned(Trigger::timer) == 4 && unsigned(Trigger::other) == 5);
static_assert(unsigned(Start::off) == 0 && unsigned(Start::on) == 1 && unsigned(Start::keep) == 2);
extern "C" Config pectin_led_discover(firmware::Tree) noexcept;
extern "C" Startup pectin_led_start(Config, Hardware *, uint64_t physical, uint64_t page_mask) noexcept;

} // namespace pectin::led
