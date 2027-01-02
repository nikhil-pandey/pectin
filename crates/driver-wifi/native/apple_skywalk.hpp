#pragma once

#include <stddef.h>

namespace pectin::wifi::native {

static_assert(kStationFrameMax == 1514);

// Each call borrows the worker's packet and queue. Between assemble and
// finish, ControlLink sends only the populated prefix on the selected lane.
extern "C" bool pectin_wifi_skywalk_receive(IOSkywalkPacketBufferPool *, IOSkywalkRxCompletionQueue *,
                                            ByteView frame) noexcept;
extern "C" size_t pectin_wifi_skywalk_assemble(IOSkywalkPacket *, uint8_t (*)[kStationFrameMax]) noexcept;
extern "C" void pectin_wifi_skywalk_finish(IOSkywalkTxCompletionQueue *, IOSkywalkPacket *, uint8_t) noexcept;

struct RingCursor {
    unsigned head, tail;
};
struct RingStep {
    unsigned slot, next;
};
struct RingCursors {
    RingCursor rings[kAccessCategories];
};

static_assert(PacketRing::kSize == 128 && kAccessCategories == 4);
static_assert(sizeof(RingCursor) == 8 && alignof(RingCursor) == 4);
static_assert(offsetof(RingCursor, head) == 0 && offsetof(RingCursor, tail) == 4);
static_assert(sizeof(RingStep) == 8 && alignof(RingStep) == 4);
static_assert(offsetof(RingStep, slot) == 0 && offsetof(RingStep, next) == 4);
static_assert(sizeof(RingCursors) == 32 && alignof(RingCursors) == 4);
static_assert(offsetof(RingCursors, rings) == 0);

extern "C" RingStep pectin_wifi_skywalk_step(RingCursor, bool push) noexcept;
extern "C" unsigned pectin_wifi_skywalk_category(RingCursors, bool transmit, unsigned skipped) noexcept;

inline bool PacketRing::push(IOSkywalkPacket *packet) noexcept {
    const auto step = pectin_wifi_skywalk_step({head_, tail_}, true);
    if (step.slot >= kSize) return false;
    packets_[step.slot] = packet;
    tail_ = step.next;
    return true;
}

inline IOSkywalkPacket *PacketRing::front() const noexcept {
    const auto step = pectin_wifi_skywalk_step({head_, tail_}, false);
    return step.slot < kSize ? packets_[step.slot] : nullptr;
}

inline void PacketRing::pop() noexcept {
    const auto step = pectin_wifi_skywalk_step({head_, tail_}, false);
    if (step.slot >= kSize) return;
    packets_[step.slot] = nullptr;
    head_ = step.next;
}

template <typename Blocked>
IOSkywalkPacket *PacketRings::select(bool transmit, Blocked &blocked, AccessCategory &category) const noexcept {
    // The endpoint lock keeps the snapshot stable. Check flow control only for
    // a non-null front, and leave the real ring untouched on rejection.
    RingCursors cursors;
    for (unsigned i = 0; i < kAccessCategories; ++i) cursors.rings[i] = {categories[i].head_, categories[i].tail_};
    unsigned skipped = 0;
    for (;;) {
        const unsigned index = pectin_wifi_skywalk_category(cursors, transmit, skipped);
        if (index >= kAccessCategories) return nullptr;
        const auto candidate = static_cast<AccessCategory>(index);
        auto *packet = categories[index].packets_[cursors.rings[index].head];
        if (packet && !blocked(candidate)) {
            category = candidate;
            return packet;
        }
        skipped |= 1u << index;
    }
}

inline bool PacketRings::waiting() const noexcept {
    const auto open = [](AccessCategory) { return false; };
    AccessCategory category{};
    return select(false, open, category) != nullptr;
}

template <typename Blocked>
IOSkywalkPacket *PacketRings::next(Blocked blocked, AccessCategory &category) noexcept {
    return select(true, blocked, category);
}

} // namespace pectin::wifi::native
