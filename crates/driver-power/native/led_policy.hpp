#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::led {

struct Heartbeat {
    uint32_t beat, short_pause, long_pause;
};

static_assert(sizeof(Config) == 5 && alignof(Config) == 1);
static_assert(offsetof(Config, active_low) == 1 && offsetof(Config, pin) == 2);
static_assert(offsetof(Config, trigger) == 3 && offsetof(Config, start) == 4);
static_assert(unsigned(Trigger::none) == 0 && unsigned(Trigger::on) == 1 && unsigned(Trigger::sd) == 2 &&
              unsigned(Trigger::heartbeat) == 3 && unsigned(Trigger::timer) == 4 && unsigned(Trigger::other) == 5);
static_assert(unsigned(Start::off) == 0 && unsigned(Start::on) == 1 && unsigned(Start::keep) == 2);
static_assert(sizeof(Heartbeat) == 12 && alignof(Heartbeat) == 4);
static_assert(offsetof(Heartbeat, short_pause) == 4 && offsetof(Heartbeat, long_pause) == 8);

extern "C" {
Config pectin_led_discover(firmware::TreeView) noexcept;
bool pectin_led_initial(Start, bool active_low, bool high) noexcept;
Heartbeat pectin_led_heartbeat(uint32_t load, int64_t scale) noexcept;
}

inline Config discover(firmware::Tree tree) noexcept {
    return pectin_led_discover(firmware::view(tree));
}

} // namespace pectin::led
