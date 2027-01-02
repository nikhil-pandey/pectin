#pragma once

#include "RP1IO.h"
#include <stddef.h>

namespace pectin::header {
constexpr unsigned pinCount = 28;
struct SavedPin {
    uint32_t control, pad;
    bool enabled, high;
};

struct Claims {
    uint32_t reserved, used, outputs;
    void *owner[pinCount];
    SavedPin saved[pinCount];
};

struct PinRegisters {
    const void *control, *pads, *rio;
    uint32_t (*read)(const void *, uint32_t) noexcept;
    void (*write)(const void *, uint32_t, uint32_t) noexcept;
};

static_assert(sizeof(SavedPin) == 12 && alignof(SavedPin) == 4);
static_assert(offsetof(SavedPin, control) == 0 && offsetof(SavedPin, pad) == 4);
static_assert(offsetof(SavedPin, enabled) == 8 && offsetof(SavedPin, high) == 9);
static_assert(sizeof(Claims) == 576 && alignof(Claims) == 8);
static_assert(offsetof(Claims, reserved) == 0 && offsetof(Claims, used) == 4);
static_assert(offsetof(Claims, outputs) == 8 && offsetof(Claims, owner) == 16 && offsetof(Claims, saved) == 240);
static_assert(sizeof(PinRegisters) == 40 && alignof(PinRegisters) == 8);
static_assert(offsetof(PinRegisters, control) == 0 && offsetof(PinRegisters, pads) == 8);
static_assert(offsetof(PinRegisters, rio) == 16 && offsetof(PinRegisters, read) == 24);
static_assert(offsetof(PinRegisters, write) == 32);
static_assert(pinCount == 28 && RP1PullUp == 1 && RP1PullDown == 2);

// All register views are synchronous. Lend Claims exclusively under the
// service lock, after zero initialization and with all mappings live.
extern "C" {
bool pectin_gpio_available(const PinRegisters *, uint32_t pin) noexcept;
void pectin_gpio_mux_pin(PinRegisters *, uint32_t pin, uint32_t function, uint32_t bias,
                         bool output, bool high, bool fast) noexcept;
bool pectin_gpio_claim(Claims *, PinRegisters *, uint32_t pin, void *client, uint32_t bias,
                       bool output, bool high) noexcept;
void pectin_gpio_release(Claims *, PinRegisters *, uint32_t pin, void *client) noexcept;
}
} // namespace pectin::header
