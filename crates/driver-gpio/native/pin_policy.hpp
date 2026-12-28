#pragma once

#include "RP1IO.h"
#include <stddef.h>

namespace pectin::header {

struct Mux {
    uint32_t control, pad;
};
static_assert(sizeof(Mux) == 8 && alignof(Mux) == 4);
static_assert(offsetof(Mux, control) == 0 && offsetof(Mux, pad) == 4);
static_assert(RP1PullUp == 1 && RP1PullDown == 2);

extern "C" {
uint32_t pectin_gpio_claim_mask(uint32_t pin, bool has_client, uint32_t reserved, uint32_t used) noexcept;
bool pectin_gpio_pin_available(uint32_t control, bool enabled) noexcept;
Mux pectin_gpio_mux(uint32_t control, uint32_t pad, uint32_t function, uint32_t bias, bool fast) noexcept;
}

} // namespace pectin::header
