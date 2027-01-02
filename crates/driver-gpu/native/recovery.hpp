#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::v3d {

enum class Transition : uint32_t { Power = 0x400, Reset = 0 };
struct TileReserve;
struct TileOverflow;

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
bool pectin_gpu_retry_due(uint64_t now, uint64_t lastAttempt) noexcept;
bool pectin_gpu_borrow_tiles(TileOverflow *, TileReserve *) noexcept;
uint32_t pectin_gpu_retire_tiles(TileOverflow *, TileReserve *, bool idle) noexcept;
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
