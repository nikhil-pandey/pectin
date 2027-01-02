#pragma once

#include <stdint.h>
#include "../../crates/platform-rp1/native/registers.hpp"

namespace pectin::platform {

// PCIe1 connects the external lane. PCIe2 serves RP1. Their 64 GiB DMA
// windows have the same bus address on Pi 5, Pi 5 D0, CM5 and CM5 Lite.
constexpr uint64_t kPcie1RcBase = 0x10'0011'0000;
constexpr uint64_t kPcie2RcBase = 0x10'0012'0000;
constexpr uint64_t kPcie1MemBase = 0x1b'0000'0000;
constexpr uint32_t kPcieExtCfgData = 0x8000;
constexpr uint32_t kPcieExtCfgIndex = 0x9000;
constexpr uint32_t kPcieMiscCtrl = 0x4008;
constexpr uint32_t kPcieMiscPcieStatus = 0x4068;
namespace pcie {

constexpr uint64_t dma_base = uint64_t{1} << 36;

// Link speed limit for PCIe1, from the firmware device tree. The Pi 5 tree
// sets max-link-speed = <2> on pcie@1000110000, and config.txt changes it
// with dtparam=pciex1_gen=<1..3>. BCM2712 supports up to Gen 3.
constexpr uint32_t default_link_speed = 2;

inline uint32_t link_speed_limit(const uint8_t *cell, uint32_t size) noexcept {
    return rp1::pectin_rp1_link_speed(cell, size);
}

template<class Registers>
void inbound(Registers &regs) noexcept {
    const auto io = rp1::registers(regs);
    rp1::pectin_rp1_inbound(&io);
}

} // namespace pcie

inline uint64_t phys_to_rp1_dma(uint64_t physical) noexcept {
    return rp1::pectin_rp1_dma(physical);
}

} // namespace pectin::platform
