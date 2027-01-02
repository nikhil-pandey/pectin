#pragma once

#include "../../crates/kernel-iokit/native/dma.hpp"
#include "io_sync.hpp"
#include "pcie.hpp"

namespace pectin::platform {

extern "C" bool pectin_board_is_d0(uint32_t revision) noexcept;

inline void dsb_ld() noexcept { asm volatile("dsb ld" ::: "memory"); }
inline void dsb_st() noexcept { asm volatile("dsb st" ::: "memory"); }

inline void configure_bcm2712_inbound_dma(MmioRegion &controller) noexcept {
    pcie::inbound(controller);
    dsb_sy();
}

} // namespace pectin::platform
