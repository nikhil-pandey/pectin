#pragma once
#include "gem.hpp"

namespace pectin::eth::gem {

constexpr unsigned header_bytes = 14;
constexpr unsigned max_frame = 1522;

#ifdef PECTIN_CPP_REFERENCE
// GEM receive checksum type maps to XNU MBUF_CSUM_DID_IP, IP_GOOD,
// DID_DATA and PSEUDO_HDR. A transport check includes the IPv4 result
// in this driver, with the verified partial sum set to all ones.
struct Checksum {
    unsigned flags, sum;
};

constexpr Checksum checksum(uint32_t status) {
    constexpr unsigned ip = 0x100 | 0x200, data = 0x400 | 0x800;
    switch ((status >> 22) & 3) {
        case 0: return {};
        case 1: return {ip, 0};
        default: return {ip | data, 0xffff};
    }
}
#endif

// One packet per receive descriptor. Re-arm every consumed slot, even
// when the frame is malformed or the replacement allocation fails.
template<unsigned Size, class Port>
unsigned drain(Descriptor *ring, unsigned &cursor, unsigned budget, unsigned capacity, Port &port) {
    unsigned taken = 0;
    port.acquire();
    while (taken < budget) {
        const auto slot = cursor;
        const auto &descriptor = ring[slot];
        if (!(descriptor.low & rx_owned)) break;
        port.acquire();
        const Received frame{descriptor.status};
        cursor = Ring<Size>::advance(slot, 1);
        ++taken;
#ifdef PECTIN_CPP_REFERENCE
        const unsigned length = frame.bytes();
        const bool complete = frame.complete();
        const bool deliver = complete && length >= header_bytes && length <= capacity;
#else
        const auto [length, complete, deliver] = frame.inspect(capacity);
#endif
        if (deliver && port.deliver(slot, length, checksum(frame.status))) continue;
        port.recycle(slot, complete);
    }
    return taken;
}

template<unsigned Capacity>
struct Outgoing {
    Fragment parts[Capacity];
    unsigned count = 0;
    bool linear = false;

#ifdef PECTIN_CPP_REFERENCE
    bool finish(bool unmappable, unsigned available, bool busy) {
        if (unmappable) {
            linear = true;
            count = 1;
            return !busy && available;
        }
        return count && count <= available;
    }

    // Once an mbuf cannot be mapped, the existing shared linear buffer
    // must carry the entire packet. It stays busy until DMA completes.
    template<class Packet, class Port>
    bool gather(Packet head, Port &port, unsigned available, bool busy) {
        for (auto part = head; part; part = port.next(part)) {
            const auto length = port.length(part);
            if (!length) continue;
            const auto address = count < Capacity ? port.map(part, length) : 0;
            if (!address) return finish(true, available, busy);
            parts[count++] = {address, uint32_t(length)};
        }
        return finish(false, available, busy);
    }
#else
    template<class Packet, class Port>
    bool gather(Packet head, Port &port, unsigned available, bool busy) {
        static_assert(Capacity > 0);
        const auto source = packet_map<Packet>(port);
        const auto result = pectin_ethernet_gather(&source, head, parts, Capacity, count, available, busy);
        count = result.count;
        if (result.linear) linear = true;
        return result.ready;
    }
#endif
};

// Only the head carries packet ownership. Retire the entire chain when
// the controller sets its used bit, including across the ring boundary.
template<unsigned Size, class Meta, class Release>
unsigned retire(Descriptor *ring, Meta *records, unsigned &tail, unsigned head,
                bool &linear_busy, Release release) {
#ifdef PECTIN_CPP_REFERENCE
    unsigned done = 0;
    while (tail != head && (ring[tail].status & tx_owned)) {
        const auto record = records[tail];
        records[tail] = {};
        if (record.uses_tx_lin) linear_busy = false;
        unsigned remaining = record.desc_count ? record.desc_count : 1;
        while (remaining--) {
            ring[tail].status = Ring<Size>::idle(tail);
            tail = Ring<Size>::advance(tail, 1);
        }
        if (record.mbuf) release(record.mbuf);
        ++done;
    }
    return done;
#else
    return reclaim(ring, records, tail, head, Ring<Size>::mask, linear_busy, release);
#endif
}

} // namespace pectin::eth::gem
