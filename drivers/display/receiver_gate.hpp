// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>
#ifdef PECTIN_RUST_DISPLAY
#include "../../crates/driver-display/native/link_policy.hpp"
#endif

namespace pectin::display_guard {

// Progressive RGB8 without repetition. Zero here means no additional
// decoded ceiling. Any limit from a raw field must already be applied.
constexpr bool permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept {
#ifdef PECTIN_RUST_DISPLAY
    if (!__builtin_is_constant_evaluated()) return pectin_display_permits(hz, limit_millions, scdc);
#endif
    if (hz == 0u || hz > 600'000'000u || (hz > 340'000'000u && !scdc)) {
        return false;
    }

    const uint32_t millions = hz / 1'000'000u + (hz % 1'000'000u != 0u);
    return limit_millions == 0u || millions <= limit_millions;
}

// previous_success covers preceding checks on this request. Only an
// acknowledged write for this request and configuration counts.
constexpr bool confirmed(bool previous_success, bool setup_required,
                         bool this_request_acknowledged) noexcept {
    return previous_success && (!setup_required || this_request_acknowledged);
}

} // namespace pectin::display_guard
