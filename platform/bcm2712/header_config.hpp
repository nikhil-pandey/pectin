#pragma once
#include "rp1_targets.hpp"

namespace pectin::header {
struct Config {
    uint32_t reserved, conflict, busClock, i2cHz, spiHz[2];
    uint8_t uarts, flow;
    bool valid, interruptMap;
    Target *targets;
};

static_assert(sizeof(Config) == 40 && alignof(Config) == 8);
static_assert(offsetof(Config, reserved) == 0 && offsetof(Config, conflict) == 4);
static_assert(offsetof(Config, busClock) == 8 && offsetof(Config, i2cHz) == 12);
static_assert(offsetof(Config, spiHz) == 16 && offsetof(Config, uarts) == 24);
static_assert(offsetof(Config, flow) == 25 && offsetof(Config, valid) == 26);
static_assert(offsetof(Config, interruptMap) == 27 && offsetof(Config, targets) == 32);

inline Config discover(firmware::Tree t, Target *targets) {
    Config config{};
    pectin_rp1_header_discover(t, targets, &config);
    return config;
}
} // namespace pectin::header
