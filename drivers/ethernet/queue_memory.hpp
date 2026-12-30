#pragma once
#include "gem.hpp"

namespace pectin::eth::gem {

// RP1 GEM DMA address registers. Queue zero has independent high halves.
// Unused priority queues point at the two parked descriptors.
constexpr uint32_t rx_base = 0x18, tx_base = 0x1c;
constexpr uint32_t rx_upper = 0x4d4, tx_upper = 0x4c8;
#ifdef PECTIN_CPP_REFERENCE
constexpr uint32_t secondary_rx = 0x480, secondary_tx = 0x440, secondary_disable = 0x620;

template<class Device>
void program_queues(Device &port, uint64_t rx, uint64_t tx, uint64_t parked, uint32_t enabled) {
    auto base = [&](uint32_t low, uint32_t high, uint64_t address) {
        port.wr32(low, uint32_t(address));
        port.wr32(high, uint32_t(address >> 32));
    };
    base(rx_base, rx_upper, rx);
    base(tx_base, tx_upper, tx);
    for (unsigned i = 0; i != 7; ++i) {
        if (!(enabled & (2u << i))) continue;
        const auto offset = i * 4;
        const auto rx_low = uint32_t(parked);
        const auto tx_low = uint32_t(parked + sizeof(Descriptor));
        port.wr32(secondary_rx + offset, rx_low);
        port.wr32(secondary_tx + offset, tx_low);
        port.wr32(secondary_disable + offset, ~0u);
    }
}
#else
template<class Device>
uint32_t program_queues(Device &port, uint64_t rx, uint64_t tx, uint64_t parked, uint32_t enabled,
                        unsigned buffer_bytes) {
    return program(port, rx, tx, parked, enabled, buffer_bytes);
}
#endif

enum PageIndex : unsigned { receive, transmit, parked, linear, page_count };

// Allocate all pages before preparing their mappings. Rings are uncached.
// The shared transmit copy is CPU-written and flushed for each packet.
template<class Memory, class DescriptorType>
bool allocate_pages(Memory &memory, DescriptorType *owners, void **mapped, uint64_t *addresses) {
#ifdef PECTIN_CPP_REFERENCE
    bool allocated = true;
    for (unsigned i = 0; i != page_count; ++i) {
        owners[i] = memory.allocate(i != linear);
        if (!owners[i]) allocated = false;
    }
    if (!allocated) return false;

    bool ready = true;
    for (unsigned i = 0; i != page_count; ++i) {
        mapped[i] = memory.prepare(owners[i], addresses[i], i != linear);
        if (!mapped[i]) ready = false;
    }
    return ready;
#else
    static_assert(receive == 0 && transmit == 1 && parked == 2 && linear == 3 && page_count == 4);
    return allocate(memory, owners, mapped, addresses);
#endif
}

} // namespace pectin::eth::gem
