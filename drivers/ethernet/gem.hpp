#pragma once

#include <stdint.h>
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-ethernet/native/ethernet_policy.hpp"
#endif

namespace pectin::eth::gem {

// GEM in 64-bit address mode, with no extended timestamp words.
struct alignas(16) Descriptor {
    volatile uint32_t low, status, high, reserved;
};
static_assert(sizeof(Descriptor) == 16);

struct Fragment {
    uint64_t address;
    uint32_t bytes;
};
#ifndef PECTIN_CPP_REFERENCE
static_assert(sizeof(Fragment) == 16 && alignof(Fragment) == 8);
static_assert(offsetof(Fragment, address) == 0 && offsetof(Fragment, bytes) == 8);
#endif

constexpr uint32_t rx_owned = 1, rx_wrap = 2;
constexpr uint32_t tx_owned = 1u << 31, tx_wrap = 1u << 30, final_fragment = 1u << 15;

#ifdef PECTIN_CPP_REFERENCE
struct Received {
    uint32_t status;
    bool complete() const noexcept { return (status & 0xc000) == 0xc000; }
    uint32_t bytes() const noexcept { return status & 0x1fff; }
};
#endif

template<unsigned Size>
struct Ring {
    static_assert(Size > 1 && (Size & (Size - 1)) == 0);
    static constexpr unsigned mask = Size - 1;

#ifdef PECTIN_CPP_REFERENCE
    static constexpr unsigned available(unsigned head, unsigned tail) noexcept {
        return (tail - head - 1) & mask;  // leave a slot between producer and consumer
    }

    static constexpr uint32_t idle(unsigned slot) noexcept {
        return tx_owned | (slot == mask ? tx_wrap : 0);
    }

    static constexpr unsigned advance(unsigned head, unsigned count) noexcept {
        return (head + count) & mask;
    }
#else
    static unsigned available(unsigned head, unsigned tail) noexcept {
        return pectin_ethernet_available(head, tail, mask);
    }

    static uint32_t idle(unsigned slot) noexcept { return pectin_ethernet_idle(slot, mask); }

    static unsigned advance(unsigned head, unsigned count) noexcept {
        return pectin_ethernet_advance(head, count, mask);
    }
#endif

    template<class Fence>
    static void receive(Descriptor *ring, unsigned slot, uint64_t address, Fence store) noexcept {
#ifdef PECTIN_CPP_REFERENCE
        const auto high = uint32_t(address >> 32);
        const auto low = (uint32_t(address) & ~3u) | (slot == mask ? rx_wrap : 0);
#else
        const auto [low, high] = pectin_ethernet_receive(address, slot, mask);
#endif
        auto &d = ring[slot];
        d.status = 0;
        d.high = high;
        d.reserved = 0;
        store();
        // GEM owns the buffer as soon as the low word clears RX_USED.
        d.low = low;
        store();
    }

    template<class Fence>
    static unsigned transmit(Descriptor *ring, unsigned head, const Fragment *fragments,
                             unsigned count, Fence store) noexcept {
#ifdef PECTIN_CPP_REFERENCE
        // Queue the last fragment first. Publish the head only once all DMA
        // addresses and the remaining status words are visible to the device.
        for (unsigned remaining = count; remaining; --remaining) {
            const auto &part = fragments[remaining - 1];
            const unsigned slot = (head + remaining - 1) & mask;
            const auto low = uint32_t(part.address);
            const auto high = uint32_t(part.address >> 32);
            const auto status = (part.bytes & 0x3fff) | (remaining == count ? final_fragment : 0) |
                                (slot == mask ? tx_wrap : 0);
            auto &d = ring[slot];
            d.low = low;
            d.high = high;
            d.reserved = 0;
            if (remaining == 1) store();
            d.status = status;
        }
        store();
        return advance(head, count);
#else
        return publish(ring, head, fragments, count, mask, store);
#endif
    }
};

#ifdef PECTIN_CPP_REFERENCE
enum class Operation : uint32_t { write = 1, read = 2 };

constexpr uint32_t maintenance(Operation op, unsigned phy, unsigned reg, uint16_t data) noexcept {
    return (1u << 30) | (uint32_t(op) << 28) | ((phy & 31) << 23) |
           ((reg & 31) << 18) | (2u << 16) | data;
}
#endif

// Clause 22 PHY management. Keep both idle waits inside the MDIO lock.
template<class Registers, class Delay>
int access(Registers &regs, Delay delay, Operation op, unsigned phy, unsigned reg,
           uint16_t data = 0) noexcept {
    constexpr unsigned status = 0x08, management = 0x34;
    const auto idle = [&]() noexcept {
        for (unsigned attempt = 0; attempt < 10000; attempt++) {
            if (regs.rd32(status) & 4) return true;
            delay(2);
        }
        return false;
    };
    if (!idle()) return -1;
    regs.wr32(management, maintenance(op, phy, reg, data));
    if (!idle()) return -1;
    return op == Operation::read ? int(regs.rd32(management) & 0xffff) : 0;
}

constexpr uint32_t mdc_div96 = 5u << 18;

#ifdef PECTIN_CPP_REFERENCE
struct Mode {
    uint32_t mbps;
    bool full;
};

// BCM54213PE AUXSTATUS[10:8]. Preserve link settings on MDIO read failure.
constexpr Mode negotiated(int aux, Mode previous) noexcept {
    constexpr Mode modes[] = {
        {1000, true}, {10, false}, {10, true}, {100, false},
        {1000, true}, {100, true}, {1000, false}, {1000, true}
    };
    if (aux < 0 || aux == 0xffff) return {previous.mbps ? previous.mbps : 1000, previous.full};
    return modes[(aux >> 8) & 7];
}

constexpr uint32_t configuration(Mode link, bool promiscuous) noexcept {
    // 128-bit bus, two-byte RX offset, checksum offload, strip FCS,
    // multicast hash, large frames, pause control without copying pauses.
    constexpr auto common = mdc_div96 | (2u << 21) | (2u << 14) | (1u << 24) | (1u << 17) |
                            (1u << 6) | (1u << 8) | (1u << 13) | (1u << 23);
    const auto speed = link.mbps == 1000 ? 1u << 10 : uint32_t(link.mbps == 100);
    return common | speed | (uint32_t(link.full) << 1) | (uint32_t(promiscuous) << 4);
}
#endif

} // namespace pectin::eth::gem
