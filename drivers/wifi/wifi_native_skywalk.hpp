#pragma once

#include "cyw43455_station.hpp"

struct IOSkywalkPacket;
struct IOSkywalkPacketBufferPool;
struct IOSkywalkRxCompletionQueue;
struct IOSkywalkTxCompletionQueue;

namespace pectin::wifi::native {

class PacketRing {
public:
    static constexpr unsigned kSize = 128;

    bool push(IOSkywalkPacket *packet) noexcept;
    IOSkywalkPacket *front() const noexcept;
    void pop() noexcept;

private:
    friend struct PacketRings;
    IOSkywalkPacket *packets_[kSize];
    unsigned head_, tail_;
};

struct PacketRings {
    PacketRing categories[kAccessCategories];

    PacketRing &operator[](AccessCategory category) noexcept { return categories[static_cast<unsigned>(category)]; }
    bool waiting() const noexcept;
    template <typename Blocked>
    IOSkywalkPacket *next(Blocked blocked, AccessCategory &category) noexcept;

private:
    template <typename Blocked>
    IOSkywalkPacket *select(bool transmit, Blocked &blocked, AccessCategory &category) const noexcept;
};

} // namespace pectin::wifi::native

#include "apple_skywalk.hpp"
