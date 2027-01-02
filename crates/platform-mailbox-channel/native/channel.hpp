#pragma once
#include <stddef.h>
#include <stdint.h>
#include "vma2_kpi.hpp"

namespace pectin::mbox::property {

// The boot thread publishes the lock and both mappings before ready, then
// publishes the interrupt lock before irq_enabled. The mailbox lock covers
// the decoder claim, all property transactions and the two counters.
struct Channel {
    bool ready, hevc_claimed, irq_enabled;
    IOLock *lock;
    MmioRegion reg, dma;
    IOSimpleLock *irq_lock;
    uint32_t irq_chan, owed, failures;
};

static_assert(sizeof(MmioRegion) == 16 && alignof(MmioRegion) == 8);
static_assert(sizeof(Channel) == 72 && alignof(Channel) == 8);
static_assert(offsetof(Channel, ready) == 0 && offsetof(Channel, hevc_claimed) == 1);
static_assert(offsetof(Channel, irq_enabled) == 2 && offsetof(Channel, lock) == 8);
static_assert(offsetof(Channel, reg) == 16 && offsetof(Channel, dma) == 32);
static_assert(offsetof(Channel, irq_lock) == 48 && offsetof(Channel, irq_chan) == 56);
static_assert(offsetof(Channel, owed) == 60 && offsetof(Channel, failures) == 64);

} // namespace pectin::mbox::property
