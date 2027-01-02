// SPDX-License-Identifier: MIT
#pragma once
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::transmit_values {
using link_synthesis::Plan;

[[nodiscard]] inline Plan make_plan(uint32_t hz) noexcept {
    Plan plan{};
    pectin_display_make_plan(hz, &plan);
    return plan;
}
} // namespace pectin::transmit_values
