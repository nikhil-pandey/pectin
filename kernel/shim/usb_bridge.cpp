#include "apple_usb_bridge.hpp"
#include "rp1_endpoint.hpp"

namespace {
// Stage 1 owns PCIe2 exclusively and runs with the MMU off.
struct Pcie2 {
    static volatile uint32_t &reg(unsigned offset) {
        return *reinterpret_cast<volatile uint32_t *>(pectin::platform::kPcie2RcBase + offset);
    }

    uint32_t rd32(unsigned offset) const {
        const uint32_t value = reg(offset);
        __asm__ volatile("dmb ld" ::: "memory");
        return value;
    }

    void wr32(unsigned offset, uint32_t value) {
        __asm__ volatile("dmb st" ::: "memory");
        reg(offset) = value;
        __asm__ volatile("dsb sy" ::: "memory");
    }
};
} // namespace

extern "C" void boot_usb_bridge(uint32_t *parent, uint64_t armIoBase) {
    using namespace pectin::apple_usb;
    Pcie2 host;
    const uint64_t base = pectin::rp1::discover(host).base;
    constexpr uint32_t length = kFunctions * kBarSize;
    // The first arm-io range has equal base and size. Leave the packed
    // window empty unless both BARs fit entirely inside that range.
    if (base < armIoBase || base - armIoBase > armIoBase - kUsbOffset - length) return;
    const uint64_t offset = base - armIoBase + kUsbOffset;
    // Apple device tree properties are only four-byte aligned.
    parent[0] = uint32_t(offset);
    parent[1] = uint32_t(offset >> 32);
    parent[2] = length;
    parent[3] = 0;
}
