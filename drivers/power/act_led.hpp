#pragma once
#include <stdint.h>

namespace pectin::aon_gpio { struct Bank; }

// The ACT LED, driven the way the firmware tree's trigger asks.
namespace pectin::led {
bool start() noexcept;
// Return the published level and mapping only when ACT follows SD activity.
const aon_gpio::Bank *sd_activity(bool active, uint32_t *mask, uint32_t *bits) noexcept;
} // namespace pectin::led
