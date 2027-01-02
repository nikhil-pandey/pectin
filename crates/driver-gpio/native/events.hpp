#pragma once

#include "controller.hpp"
#include <stddef.h>

namespace pectin::header {

struct EdgeCollection {
    uint32_t edges;
    bool ready;
};

static_assert(RP1Falling == 1 && RP1Rising == 2);
static_assert(sizeof(Controller::Events) == 8 && alignof(Controller::Events) == 4);
static_assert(offsetof(Controller::Events, rising) == 0 && offsetof(Controller::Events, falling) == 4);
static_assert(sizeof(EdgeCollection) == 8 && alignof(EdgeCollection) == 4);
static_assert(offsetof(EdgeCollection, edges) == 0 && offsetof(EdgeCollection, ready) == 4);

extern "C" {
bool pectin_gpio_capture_edges(PinRegisters *, uint32_t pin, Controller::Events *) noexcept;
EdgeCollection pectin_gpio_collect_edges(Controller::Events events, bool wait) noexcept;
}

} // namespace pectin::header
