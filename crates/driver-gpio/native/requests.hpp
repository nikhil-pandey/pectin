#pragma once

#include "RP1IO.h"
#include "pins.hpp"
#include <stddef.h>

namespace pectin::header {

enum class Interface : uint8_t { gpio = 0, i2c = 1, spi = 2 };

struct Inventory {
    uint32_t reserved, claimed, i2cHz, spiMask, interrupts;
};
static_assert(sizeof(Inventory) == 20 && alignof(Inventory) == 4);
static_assert(offsetof(Inventory, reserved) == 0 && offsetof(Inventory, claimed) == 4);
static_assert(offsetof(Inventory, i2cHz) == 8 && offsetof(Inventory, spiMask) == 12);
static_assert(offsetof(Inventory, interrupts) == 16);

// Keep the operation numbers and the borrowed header in sync with requests.rs.
static_assert(RP1Inventory == 0 && RP1Claim == 1 && RP1Read == 2 && RP1Write == 3);
static_assert(RP1Release == 4 && RP1Edges == 5 && RP1I2CTransfer == 6 && RP1SPITransfer == 7 && RP1Watch == 8);
static_assert(RP1Version == 1 && RP1MaxBytes == 256 && pinCount == 28);
static_assert(RP1Input == 0 && RP1Output == 1 && RP1NoPull == 0 && RP1PullUp == 1 && RP1PullDown == 2);
static_assert(alignof(RP1Request) == 4 && offsetof(RP1Request, bytes) == 40);
static_assert(offsetof(RP1Request, version) == 0 && offsetof(RP1Request, target) == 4);
static_assert(offsetof(RP1Request, direction) == 8 && offsetof(RP1Request, bias) == 12);
static_assert(offsetof(RP1Request, level) == 16 && offsetof(RP1Request, mode) == 20);
static_assert(offsetof(RP1Request, hz) == 24 && offsetof(RP1Request, writeCount) == 28);
static_assert(offsetof(RP1Request, readCount) == 32 && offsetof(RP1Request, timeoutMs) == 36);

extern "C" {
Inventory pectin_gpio_inventory(Interface port, uint32_t reserved, uint32_t claimed, uint32_t enabled,
                                uint32_t i2cHz, uint32_t spi0Hz, uint32_t spi1Hz) noexcept;
bool pectin_gpio_accepts(Interface port, uint32_t op) noexcept;
bool pectin_gpio_permits(uint32_t op, bool localUser, uint32_t uid) noexcept;
bool pectin_gpio_valid(uint32_t op, const RP1Request *request) noexcept;
}

inline bool accepts(Interface port, unsigned op) noexcept {
    return pectin_gpio_accepts(port, op);
}

inline bool permits(unsigned op, bool localUser, uint32_t uid) noexcept {
    return pectin_gpio_permits(op, localUser, uid);
}

inline bool valid(unsigned op, const RP1Request &request) noexcept {
    return pectin_gpio_valid(op, &request);
}

} // namespace pectin::header
