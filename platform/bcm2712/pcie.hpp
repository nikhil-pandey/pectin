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

// Encode an inbound window from its bus address, CPU address and size.
// BAR2 predates the extra windows and has only a low remap register.
// BAR4..7 use consecutive 64-bit configuration and remap register pairs.
struct Window {
    unsigned bar;
    uint64_t bus;
    uint64_t host;
    unsigned log2_size;

    constexpr uint32_t config() const noexcept {
        return bar == 2 ? 0x4034 : 0x40d4 + 8 * (bar - 4);
    }
    constexpr uint32_t remap() const noexcept {
        return bar == 2 ? 0x40b4 : 0x410c + 8 * (bar - 4);
    }
};

template<class Registers>
void inbound(Registers &regs) noexcept {
    const auto io = rp1::registers(regs);
    rp1::pectin_rp1_inbound(&io);
}

} // namespace pcie

inline uint64_t phys_to_bcm2712_dma(uint64_t physical) noexcept {
    return rp1::pectin_rp1_dma(physical);
}

inline uint64_t phys_to_rp1_dma(uint64_t physical) noexcept {
    return phys_to_bcm2712_dma(physical);
}

} // namespace pectin::platform
