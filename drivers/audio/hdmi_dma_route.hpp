// SPDX-License-Identifier: MIT
#pragma once

#include "dma_window.hpp"

namespace pectin::hdmi_dma {

// The BCM2712 DMA4 register window starts at channel 6 with a 0x100-byte stride.
inline constexpr uint32_t channel = 10;
inline constexpr auto registers = dma_window::channel_window(
    {0x1000010600ULL, 0x600}, {6, 0x100}, channel, 0x7c0);
static_assert(registers.size > 0 && registers.size <= UINT32_MAX);

} // namespace pectin::hdmi_dma
