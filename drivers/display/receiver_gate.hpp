// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>
#include "../../crates/driver-display/native/link_policy.hpp"

namespace pectin::display_guard {

// Progressive RGB8 without repetition. Zero here means no additional
// decoded ceiling. Any limit from a raw field must already be applied.
inline bool permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept {
    return pectin_display_permits(hz, limit_millions, scdc);
}

} // namespace pectin::display_guard
