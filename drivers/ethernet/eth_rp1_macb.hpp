#pragma once
/* RP1 Cadence GEM Gigabit Ethernet (0x1f00100000) driver for macOS 27.2.1. */

#include <stdint.h>

namespace pectin::eth {

void prepare_boot_mac() noexcept;
bool register_ethernet() noexcept;
bool get_mac_address(uint8_t out_mac[6]) noexcept;

}  // namespace pectin::eth
