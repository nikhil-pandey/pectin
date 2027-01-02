#pragma once
#include "firmware_tree.hpp"
#include "rp1_targets.hpp"
#include "rp1_interrupts.hpp"

namespace pectin::header {
constexpr uint32_t i2cPins = 3u << 2, spiPins = 31u << 7;
constexpr unsigned txPin(unsigned i) { return i ? (i-1)*4 : 14; }
constexpr uint32_t uartPins(unsigned i, bool flow) { return (flow ? 15u : 3u) << txPin(i); }
constexpr uint32_t uartOffset(unsigned i) { return 0x30000 + 0x4000*i; }

struct Config {
    uint32_t reserved, conflict, busClock, i2cHz, spiHz[2];
    uint8_t uarts, flow;
    bool valid, interruptMap;
    Target *targets;
    void reserve(uint32_t pins) { pectin_rp1_reserve(this, pins); }
    void resolve() { pectin_rp1_resolve(this); }
};

static_assert(sizeof(Config) == 40 && alignof(Config) == 8);
static_assert(offsetof(Config, reserved) == 0 && offsetof(Config, conflict) == 4);
static_assert(offsetof(Config, busClock) == 8 && offsetof(Config, i2cHz) == 12);
static_assert(offsetof(Config, spiHz) == 16 && offsetof(Config, uarts) == 24);
static_assert(offsetof(Config, flow) == 25 && offsetof(Config, valid) == 26);
static_assert(offsetof(Config, interruptMap) == 27 && offsetof(Config, targets) == 32);

inline constexpr unsigned kI2cVector = 9u;
inline constexpr unsigned kSpiVector = 10u;

constexpr unsigned source(unsigned vector) {
    return vector == 0 ? 0 : vector == 1 ? 25 : vector == kI2cVector ? 8 : vector == kSpiVector ? 19 : 40 + vector;
}
static_assert(source(kI2cVector) == 8 && source(kSpiVector) == 19);

inline Config discover(firmware::Tree t, bool headerConsole,Target *targets=nullptr) {
    Config config{};
    pectin_rp1_header_discover(t, headerConsole, targets, &config);
    return config;
}
} // namespace pectin::header
