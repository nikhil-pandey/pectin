#pragma once

#include <stddef.h>

struct IOSkywalkPacket;
struct IOSkywalkPacketBufferPool;
struct IOSkywalkRxCompletionQueue;
struct IOSkywalkTxCompletionQueue;

namespace pectin::wifi::native {

// The registry producer and radio worker borrow these rings only while
// holding the endpoint lock. Each category keeps one slot free.
inline constexpr unsigned kAccessCategories = 4;
struct PacketRing {
    static constexpr unsigned kSize = 128;
    IOSkywalkPacket *packets[kSize];
    unsigned head, tail;
};
struct PacketRings {
    PacketRing categories[kAccessCategories];
};

// The worker pins these references before the first scan. The registry
// installs the completion queue only after initial radio preparation.
struct TxService {
    IOLock *lock;
    IOSkywalkTxCompletionQueue *const *queue;
    PacketRings *rings;
    uint64_t *sent;
    uint64_t *published;
};

static_assert(kStationFrameMax == 1514);
static_assert(sizeof(PacketRing) == 1032 && alignof(PacketRing) == 8);
static_assert(offsetof(PacketRing, packets) == 0 && offsetof(PacketRing, head) == 1024);
static_assert(offsetof(PacketRing, tail) == 1028);
static_assert(sizeof(PacketRings) == 4128 && alignof(PacketRings) == 8);
static_assert(offsetof(PacketRings, categories) == 0);
static_assert(sizeof(TxService) == 40 && alignof(TxService) == 8);
static_assert(offsetof(TxService, lock) == 0 && offsetof(TxService, queue) == 8);
static_assert(offsetof(TxService, rings) == 16 && offsetof(TxService, sent) == 24);
static_assert(offsetof(TxService, published) == 32);
static_assert(__atomic_always_lock_free(sizeof(uint64_t), nullptr));

extern "C" bool pectin_wifi_skywalk_receive(IOSkywalkPacketBufferPool *, IOSkywalkRxCompletionQueue *,
                                            ByteView frame) noexcept;
extern "C" unsigned pectin_wifi_skywalk_submit(PacketRing *, IOSkywalkPacket *const *, unsigned) noexcept;
extern "C" ControlLink::TxRing pectin_wifi_skywalk_service(LinkWorker) noexcept;

} // namespace pectin::wifi::native
