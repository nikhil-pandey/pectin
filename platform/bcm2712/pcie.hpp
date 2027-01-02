#pragma once

#include <stdint.h>
#include "../../crates/platform-rp1/native/registers.hpp"

namespace pectin::platform {

// PCIe1 connects the external lane. PCIe2 serves RP1. Their 64 GiB DMA
// windows have the same bus address on Pi 5, Pi 5 D0, CM5 and CM5 Lite.
constexpr uint64_t kPcie1RcBase = 0x10'0011'0000;
constexpr uint64_t kPcie1MemBase = 0x1b'0000'0000;
constexpr uint32_t kPcieExtCfgData = 0x8000;
constexpr uint32_t kPcieExtCfgIndex = 0x9000;
constexpr uint32_t kPcieMiscCtrl = 0x4008;
constexpr uint32_t kPcieMiscPcieStatus = 0x4068;
namespace pcie {

template<class Registers>
void inbound(Registers &regs) noexcept {
    const auto io = rp1::registers(regs);
    rp1::pectin_rp1_inbound(&io);
}

} // namespace pcie

} // namespace pectin::platform
