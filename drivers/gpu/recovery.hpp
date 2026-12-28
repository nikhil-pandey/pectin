#pragma once
#include <stdint.h>
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-gpu/native/recovery.hpp"
#endif

namespace pectin::v3d {

#ifdef PECTIN_CPP_REFERENCE
// The system management block remains accessible during reset. Do not query
// the core or hub until the transition has completed.
enum class Transition : uint32_t { Power = 0x400, Reset = 0 };

template<class Registers, class Delay>
bool transition(Registers &sms, Transition action, Delay delay) noexcept {
    const auto offset = static_cast<uint32_t>(action);
    const bool power = action == Transition::Power;
    sms.wr32(offset, power ? (1u << 29) : 4u);
    for (unsigned left = 100000; left; --left) {
        const unsigned phase = sms.rd32(offset) & 15;
        if (power ? phase == 0 : (phase != 0xa && phase != 0xb)) return true;
        delay(1u);
    }
    return false;
}
#endif

// Mapping writers publish under the buffer lock. Only the hardware queue
// consumes the notification, immediately before submitting a job. Claim
// before flushing so new mappings published during the wait remain pending.
struct MappingChanges {
    bool pending;

    void publish() noexcept {
        __atomic_store_n(&pending, true, __ATOMIC_RELEASE);
    }
    bool idle() const noexcept {
        return !__atomic_load_n(&pending, __ATOMIC_ACQUIRE);
    }
    template<class Flush>
    bool synchronize(Flush flush, bool force = false) noexcept {
        if (!__atomic_exchange_n(&pending, false, __ATOMIC_ACQ_REL) && !force) return true;
        if (flush()) return true;
        publish();
        return false;
    }
};

#ifdef PECTIN_CPP_REFERENCE
// Both controller commands must complete before consumers may use the result.
template<class IssueAndWait>
bool finish_writes(IssueAndWait command) noexcept {
    return command(1u << 8, 1u << 8) && command(1u | (2u << 1), 1u);
}
#endif

// Reset and retry decisions are serialized by hw_lock. Buffer teardown
// checks blocked() independently under the BO table lock.
struct Recovery {
    bool unavailable;
    uint64_t lastAttempt;
    uint64_t completed, failed;

    bool blocked() const noexcept {
        return __atomic_load_n(&unavailable, __ATOMIC_ACQUIRE);
    }

    template<class Reset, class Restore, class Clock>
    bool attempt(Reset reset, Restore restore, Clock clock) noexcept {
        const bool ready = reset() && restore();
        lastAttempt = clock();
        __atomic_store_n(&unavailable, !ready, __ATOMIC_RELEASE);
        __atomic_add_fetch(ready ? &completed : &failed, 1ULL, __ATOMIC_RELAXED);
        return ready;
    }

    template<class Clock, class Retry>
    bool ready(Clock clock, Retry retry) const noexcept {
#ifdef PECTIN_CPP_REFERENCE
        return !blocked() || (clock() - lastAttempt >= 1000000 && retry());
#else
        return !blocked() || (pectin_gpu_retry_due(clock(), lastAttempt) && retry());
#endif
    }
};

// The binner can consume one preallocated region and up to four temporary
// allocations. A job owns these through rendering, even across a queue handoff.
struct TileReserve {
    enum class State : uint8_t { Free, InUse, Quarantined };
    State state;
    uint32_t address, bytes;
};

struct TileOverflow {
    static constexpr unsigned limit = 4;
    static constexpr unsigned chunk = 2 * 1024 * 1024;
    uint32_t handles[limit];
    unsigned count;
    bool borrowed;

    unsigned regions() const noexcept { return count + unsigned(borrowed); }

    bool borrow(TileReserve &pool) noexcept {
#ifdef PECTIN_CPP_REFERENCE
        if (pool.state != TileReserve::State::Free || !pool.address || !pool.bytes || borrowed) return false;
        pool.state = TileReserve::State::InUse;
        borrowed = true;
        return true;
#else
        return pectin_gpu_borrow_tiles(this, &pool);
#endif
    }

    template<class Release>
    unsigned retire(TileReserve &pool, bool idle, Release release) noexcept {
#ifdef PECTIN_CPP_REFERENCE
        if (borrowed) {
            pool.state = idle ? TileReserve::State::Free : TileReserve::State::Quarantined;
            borrowed = false;
        }
        // Never return pages to the allocator after an unconfirmed reset.
        // Consume the ticket even then, so repeated cleanup cannot free them.
        const unsigned n = count;
        count = 0;
#else
        const auto n = pectin_gpu_retire_tiles(this, &pool, idle);
#endif
        if (!idle) return n;
        if (n) release(handles, n);
        return 0;
    }
};

#ifndef PECTIN_CPP_REFERENCE
static_assert(sizeof(TileReserve) == 12 && alignof(TileReserve) == 4);
static_assert(offsetof(TileReserve, address) == 4 && offsetof(TileReserve, bytes) == 8);
static_assert(sizeof(TileOverflow) == 24 && alignof(TileOverflow) == 4);
static_assert(offsetof(TileOverflow, count) == 16 && offsetof(TileOverflow, borrowed) == 20);
#endif

} // namespace pectin::v3d
