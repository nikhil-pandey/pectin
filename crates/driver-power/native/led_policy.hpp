#pragma once
#include <stddef.h>
#include <stdint.h>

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

struct Hardware {
    aon_gpio::Activity activity;
    bool (*map)(const IoPages *, size_t) noexcept;
};
static_assert(sizeof(Hardware) == 32 && alignof(Hardware) == 8);
static_assert(offsetof(Hardware, activity) == 0 && offsetof(Hardware, map) == 24);
extern Hardware hardware;

} // namespace pectin::led
