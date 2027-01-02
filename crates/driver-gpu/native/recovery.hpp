#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::v3d {

enum class Transition : uint32_t { Power = 0x400, Reset = 0 };

// Reset and retry decisions are serialized by hw_lock. Buffer teardown
// checks blocked() independently under the BO table lock.
struct Recovery {
    bool unavailable;
    uint64_t lastAttempt;
    uint64_t completed, failed;

    bool blocked() const noexcept {
        return __atomic_load_n(&unavailable, __ATOMIC_ACQUIRE);
    }
};
static_assert(sizeof(Recovery) == 32 && alignof(Recovery) == 8);
static_assert(offsetof(Recovery, unavailable) == 0 && offsetof(Recovery, lastAttempt) == 8);
static_assert(offsetof(Recovery, completed) == 16 && offsetof(Recovery, failed) == 24);
enum class Readiness : uint8_t { Ready, Blocked, Retry };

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
};

struct TileRetirement {
    uint32_t release, retained;
};
static_assert(sizeof(TileRetirement) == 8 && alignof(TileRetirement) == 4);
static_assert(offsetof(TileRetirement, release) == 0 && offsetof(TileRetirement, retained) == 4);
static_assert(sizeof(TileReserve) == 12 && alignof(TileReserve) == 4);
static_assert(offsetof(TileReserve, address) == 4 && offsetof(TileReserve, bytes) == 8);
static_assert(sizeof(TileOverflow) == 24 && alignof(TileOverflow) == 4);
static_assert(offsetof(TileOverflow, count) == 16 && offsetof(TileOverflow, borrowed) == 20);

// Zero-initialized in the V3D state. Rust owns every atomic access.
struct MappingChanges {
    bool pending;
};
static_assert(sizeof(MappingChanges) == 1 && alignof(MappingChanges) == 1);

extern "C" {
void pectin_gpu_publish_mappings(MappingChanges *) noexcept;
bool pectin_gpu_mappings_idle(const MappingChanges *) noexcept;
bool pectin_gpu_sync_mappings(MappingChanges *, bool force, bool (*flush)() noexcept) noexcept;
bool pectin_gpu_transition(uint32_t offset, void *context,
                           void (*write)(void *, uint32_t, uint32_t) noexcept,
                           uint32_t (*read)(void *, uint32_t) noexcept,
                           void (*delay)(void *, uint32_t) noexcept) noexcept;
bool pectin_gpu_finish_writes(void *context, bool (*command)(void *, uint32_t, uint32_t) noexcept) noexcept;
Readiness pectin_gpu_readiness(const Recovery *, uint64_t (*clock)() noexcept) noexcept;
bool pectin_gpu_recover(Recovery *, bool reset, MappingChanges *, void (*program)() noexcept,
                        bool (*flush)() noexcept, uint64_t (*clock)() noexcept) noexcept;
bool pectin_gpu_borrow_tiles(TileOverflow *, TileReserve *) noexcept;
TileRetirement pectin_gpu_retire_tiles(TileOverflow *, TileReserve *, bool idle) noexcept;
}

// The hardware lock protects the register mapping during recovery. During
// initial power-on it belongs exclusively to the startup thread.
template<class Registers, class Delay>
bool transition(Registers &sms, Transition action, Delay delay) noexcept {
    struct Context {
        Registers &sms;
        Delay &delay;
    } context{sms, delay};
    return pectin_gpu_transition(static_cast<uint32_t>(action), &context,
        [](void *ctx, uint32_t offset, uint32_t value) noexcept {
            static_cast<Context *>(ctx)->sms.wr32(offset, value);
        },
        [](void *ctx, uint32_t offset) noexcept {
            return static_cast<Context *>(ctx)->sms.rd32(offset);
        },
        [](void *ctx, uint32_t us) noexcept {
            static_cast<Context *>(ctx)->delay(us);
        });
}

template<class IssueAndWait>
bool finish_writes(IssueAndWait command) noexcept {
    return pectin_gpu_finish_writes(&command, [](void *ctx, uint32_t value, uint32_t busy) noexcept {
        return (*static_cast<IssueAndWait *>(ctx))(value, busy);
    });
}

} // namespace pectin::v3d
