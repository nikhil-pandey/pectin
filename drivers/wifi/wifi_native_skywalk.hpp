#pragma once

#include "cyw43455_station.hpp"

struct IOSkywalkPacket;
struct IOSkywalkPacketBufferPool;
struct IOSkywalkRxCompletionQueue;
struct IOSkywalkTxCompletionQueue;

namespace pectin::wifi {
class ControlLink;
}

namespace pectin::wifi::native {

enum class PacketTransmission : uint8_t { Sent, Retry, Dropped };
using SendFrame = PacketTransmission (*)(void *, ByteView) noexcept;

// Use the registered IOSkywalkNetworkPacket pool on its owning worker. On error the
// packet is returned to its pool. A successful enqueue transfers ownership.
bool receive_skywalk_frame(IOSkywalkPacketBufferPool &pool, IOSkywalkRxCompletionQueue &queue,
                           ByteView frame) noexcept;

// A submitted TX packet belongs to the caller until completion. Retry keeps
// it pending and leaves the queue untouched. Sent and Dropped both complete it.
PacketTransmission transmit_skywalk_packet(IOSkywalkTxCompletionQueue &queue, IOSkywalkPacket &packet,
                                           SendFrame send, void *context) noexcept;
PacketTransmission transmit_skywalk_packet(ControlLink &radio, IOSkywalkTxCompletionQueue &queue,
                                           IOSkywalkPacket &packet, AccessCategory category) noexcept;

class PacketRing {
public:
    static constexpr unsigned kSize = 128;

#if defined(PECTIN_RUST_WIFI)
    bool push(IOSkywalkPacket *packet) noexcept;
    IOSkywalkPacket *front() const noexcept;
    void pop() noexcept;
#else
    bool push(IOSkywalkPacket *packet) noexcept {
        const unsigned next = (tail_ + 1u) % kSize;
        if (next == head_) return false;
        packets_[tail_] = packet;
        tail_ = next;
        return true;
    }
    IOSkywalkPacket *front() const noexcept { return head_ == tail_ ? nullptr : packets_[head_]; }
    void pop() noexcept {
        if (head_ == tail_) return;
        packets_[head_] = nullptr;
        head_ = (head_ + 1u) % kSize;
    }
#endif

private:
    friend struct PacketRings;
    IOSkywalkPacket *packets_[kSize];
    unsigned head_, tail_;
};

struct PacketRings {
    PacketRing categories[kAccessCategories];

    PacketRing &operator[](AccessCategory category) noexcept { return categories[static_cast<unsigned>(category)]; }
#if defined(PECTIN_RUST_WIFI)
    bool waiting() const noexcept;
    template <typename Blocked>
    IOSkywalkPacket *next(Blocked blocked, AccessCategory &category) noexcept;

private:
    template <typename Blocked>
    IOSkywalkPacket *select(bool transmit, Blocked &blocked, AccessCategory &category) const noexcept;
#else
    bool waiting() const noexcept {
        for (const auto &ring : categories) if (ring.front()) return true;
        return false;
    }
    // The first packet of the most urgent category that isn't blocked.
    template <typename Blocked>
    IOSkywalkPacket *next(Blocked blocked, AccessCategory &category) noexcept {
        for (const auto candidate : kTransmitOrder) {
            auto *packet = (*this)[candidate].front();
            if (!packet || blocked(candidate)) continue;
            category = candidate;
            return packet;
        }
        return nullptr;
    }
#endif
};

} // namespace pectin::wifi::native

#if defined(PECTIN_RUST_WIFI)
#include "apple_skywalk.hpp"
#endif
