// SPDX-License-Identifier: MIT
#pragma once

#include "hdmi_clock_bcm2712.hpp"

namespace pectin::phy_sequence {

// The PHY programs these nine consecutive PLL words while the port is disabled.
inline constexpr uint32_t pll[] = {
    0x810c6000, 0x00b8c451, 0x46402e31,
    0x00b8c005, 0x42410261, 0xcc021001,
    0xc8301c80, 0xb0804444, 0xf80f8000,
};

} // namespace pectin::phy_sequence
