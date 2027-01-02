#pragma once
#include "pcie.hpp"

namespace pectin::rp1::msi {
constexpr unsigned usb0 = 31, usb1 = 36, usbLines = 4;
// RP1 source of the Ethernet controller, and its vector on /arm-io/rp1-msi.
constexpr unsigned eth = 6, ethVector = 6;
// PCIe1's first MIP1 vector. MIP1 hands vectors 8 to 15 to GIC SPIs 255 to 262
// (msi-ranges base 247 plus brcm,msi-offset 8), and the MSI data is the vector.
constexpr unsigned nvmeVector = 8, nvmeIntid = 32 + 247 + nvmeVector;
constexpr unsigned intid(unsigned vector) { return 160 + vector; }
static_assert(usbLines == 4 && intid(usb0) == 191 && intid(usb1) == 196);
enum class Trigger { edge, level };

extern "C" bool pectin_rp1_prepare(uint64_t base) noexcept;
extern "C" bool pectin_rp1_route(unsigned line, unsigned vector, bool level, unsigned lines) noexcept;
extern "C" void pectin_rp1_acknowledge(unsigned line) noexcept;
inline bool prepare(uint64_t base) { return pectin_rp1_prepare(base); }
inline bool route(unsigned line, unsigned vector, Trigger trigger, unsigned lines = 1) {
    return pectin_rp1_route(line, vector, trigger == Trigger::level, lines);
}
inline void acknowledge(unsigned line) { pectin_rp1_acknowledge(line); }

// The PCIe inbound window and every MSI-X entry use the same MIP0 address.
// PCIe1 sends the same address to MIP1 through its own window.
constexpr uint64_t messageAddress = 0xff'ffff'f000;
constexpr uint64_t mip1Base = 0x10'0013'1000;
constexpr uint32_t mipSize = 0xc0;

// PCIe1 may reuse an enabled BAR7 that firmware mapped to the MIP1 page.
template <class IO> bool map_message_window(IO &host, uint64_t mip) {
    const auto io = registers(host);
    return pectin_rp1_map_message_window(&io, mip);
}

namespace mip0 {
constexpr unsigned hostConfig = 0x20, hostMask = 0x40, vpuMask = 0x60;
} // namespace mip0

} // namespace pectin::rp1::msi
