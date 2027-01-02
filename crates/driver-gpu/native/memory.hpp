#pragma once
#include <stddef.h>
#include <stdint.h>
#include "../../../drivers/gpu/jobs.h"

namespace pectin::v3d {

struct PageRange {
    uint32_t first, end;
    uint32_t count() const { return end - first; }
};

struct ArenaState {
    uint32_t used, frontier, lost;
};

struct PhysicalRun {
    uint64_t address, bytes;
};

struct UseState {
    uint8_t users;
    bool released;
};

struct BufferBounds {
    uint64_t size;
    uint32_t base;
    bool used;
};

// Use the original span's trailing padding for the locked BO snapshot.
// The worker consumes only kvaddr, size and post_sync after unlocking.
enum SyncFlags : uint8_t { SyncAllocated = 1, SyncMapped = 2, SyncCleaned = 4 };
struct SyncSpan {
    void *kvaddr;
    size_t size;
    bool post_sync;
    uint8_t flags;
    uint16_t slot;
    uint32_t base;
};

struct CachePlan {
    uint64_t skipped_bytes;
    uint32_t skipped_syncs, count;
};

// Borrow the active command payload and the job's zero-initialized handle
// array. Neither the queue union nor its pin records cross the boundary.
struct QueueWork {
    const PectinClJob *commands;
    const uint32_t (*handles)[PECTIN_JOB_BUFFERS];
    uintptr_t owner;
    uint32_t count;
    bool private_memory, compute, cancelled, cache_sync;
};
enum class Overlap : uint8_t { None, Bin, Compute };

struct BufferTable {
    const uint16_t *entries;
    const void *buffers;
    BufferBounds (*bounds)(const void *, uint16_t slot) noexcept;
    uint32_t slots;
};

// Borrow only the active job payload. The queue's union and private BO layout
// stay native. Direct and queued requests use the same engine selectors here.
struct Endpoints {
    const PectinClJob *commands;
    uint32_t method, first, second;

    Endpoints(const PectinClJob &job) noexcept
        : commands(&job), method(PECTIN_SUBMIT_CL), first(0), second(0) {}
    Endpoints(const PectinTfuJob &job) noexcept
        : commands(nullptr), method(PECTIN_SUBMIT_TFU), first(job.iia), second(job.ioa) {}
    Endpoints(const PectinCsdJob &job) noexcept
        : commands(nullptr), method(PECTIN_SUBMIT_CSD), first(job.cfg[5]), second(job.cfg[6]) {}
};

static_assert(PECTIN_DESKTOP_JOBS == 256 && PECTIN_CLIENT_JOBS == 64 && PECTIN_JOB_BUFFERS == 64);
static_assert(sizeof(PageRange) == 8 && alignof(PageRange) == 4 && offsetof(PageRange, end) == 4);
static_assert(sizeof(ArenaState) == 12 && alignof(ArenaState) == 4);
static_assert(offsetof(ArenaState, frontier) == 4 && offsetof(ArenaState, lost) == 8);
static_assert(sizeof(PhysicalRun) == 16 && alignof(PhysicalRun) == 8 && offsetof(PhysicalRun, bytes) == 8);
static_assert(sizeof(UseState) == 2 && alignof(UseState) == 1 && offsetof(UseState, released) == 1);
static_assert(sizeof(BufferBounds) == 16 && alignof(BufferBounds) == 8);
static_assert(offsetof(BufferBounds, base) == 8 && offsetof(BufferBounds, used) == 12);
static_assert(sizeof(SyncSpan) == 24 && alignof(SyncSpan) == 8);
static_assert(offsetof(SyncSpan, kvaddr) == 0 && offsetof(SyncSpan, size) == 8);
static_assert(offsetof(SyncSpan, post_sync) == 16 && offsetof(SyncSpan, flags) == 17);
static_assert(offsetof(SyncSpan, slot) == 18 && offsetof(SyncSpan, base) == 20);
static_assert(sizeof(CachePlan) == 16 && alignof(CachePlan) == 8);
static_assert(offsetof(CachePlan, skipped_bytes) == 0 && offsetof(CachePlan, skipped_syncs) == 8);
static_assert(offsetof(CachePlan, count) == 12);
static_assert(sizeof(QueueWork) == 32 && alignof(QueueWork) == 8);
static_assert(offsetof(QueueWork, commands) == 0 && offsetof(QueueWork, handles) == 8);
static_assert(offsetof(QueueWork, owner) == 16 && offsetof(QueueWork, count) == 24);
static_assert(offsetof(QueueWork, private_memory) == 28 && offsetof(QueueWork, compute) == 29);
static_assert(offsetof(QueueWork, cancelled) == 30 && offsetof(QueueWork, cache_sync) == 31);
static_assert(sizeof(BufferTable) == 32 && alignof(BufferTable) == 8);
static_assert(offsetof(BufferTable, buffers) == 8 && offsetof(BufferTable, bounds) == 16);
static_assert(offsetof(BufferTable, slots) == 24);
static_assert(sizeof(Endpoints) == 24 && alignof(Endpoints) == 8);
static_assert(offsetof(Endpoints, method) == 8 && offsetof(Endpoints, first) == 12);
static_assert(offsetof(Endpoints, second) == 16);
static_assert(PECTIN_SUBMIT_TFU == 4 && PECTIN_SUBMIT_CL == 5 && PECTIN_SUBMIT_CSD == 6);
static_assert(alignof(PectinClJob) == 4 && offsetof(PectinClJob, bcl_end) == 4);
static_assert(offsetof(PectinClJob, rcl_start) == 8 && offsetof(PectinClJob, rcl_end) == 12);
static_assert(offsetof(PectinClJob, qms) == 20 && offsetof(PectinClJob, qts) == 24);

extern "C" {
PageRange pectin_gpu_take_pages(ArenaState *, PageRange *, uint32_t pages, uint32_t limit) noexcept;
void pectin_gpu_give_pages(ArenaState *, PageRange *, PageRange, uint32_t capacity) noexcept;
bool pectin_gpu_populate(PageRange, uint64_t length, void *context,
                         PhysicalRun (*next)(void *, uint64_t) noexcept,
                         void (*write)(void *, uint32_t, uint32_t, uint32_t) noexcept) noexcept;
bool pectin_gpu_endpoints(const BufferTable *, const Endpoints *, uintptr_t owner,
                          bool (*authorize)(uintptr_t, uint16_t, bool, uint32_t *) noexcept,
                          uint32_t *handles, uint32_t *count) noexcept;
CachePlan pectin_gpu_cache_plan(SyncSpan *, uint32_t count, const PectinClJob *, bool d4) noexcept;
int pectin_gpu_queue_room(uint32_t queued, uint32_t clients, int desktop) noexcept;
Overlap pectin_gpu_overlap(const QueueWork *, const QueueWork *) noexcept;
bool pectin_gpu_pin(UseState *) noexcept;
bool pectin_gpu_unpin(UseState *) noexcept;
bool pectin_gpu_release(UseState *) noexcept;
}

// The BO lock protects the backing storage and the counters. Pass a local
// snapshot so the statistics reader can still sample the native counters.
template<uint32_t Entries, uint32_t Capacity>
struct PageArena {
    static constexpr uint32_t group = 16;
    static constexpr uint32_t base = 0x01000000u >> 12;
    static constexpr uint32_t limit = Entries - group;
    static constexpr uint32_t storage_bytes = sizeof(PageRange) * Capacity;
    static_assert(Entries > base + group && Capacity);

    PageRange *holes;
    uint32_t used, frontier, lost;

    void reset(PageRange *storage) {
        holes = storage;
        used = lost = 0;
        frontier = base;
    }

    PageRange take(uint32_t pages) {
        ArenaState state{used, frontier, lost};
        const auto range = pectin_gpu_take_pages(&state, holes, pages, limit);
        used = state.used;
        frontier = state.frontier;
        return range;
    }

    void give(PageRange range) {
        ArenaState state{used, frontier, lost};
        pectin_gpu_give_pages(&state, holes, range, Capacity);
        used = state.used;
        frontier = state.frontier;
        lost = state.lost;
    }
};

// The native caller owns the descriptor and device-visible table. A zero
// entry requests rollback in reverse order before the caller publishes edits.
struct PageTable {
    static constexpr uint64_t unit = 4096;
    static constexpr uint64_t limit = uint64_t{1} << 36;
    static constexpr uint32_t valid = 1u << 28;
    static constexpr uint32_t writable = (1u << 29) | valid;
    volatile uint32_t *entries;

    void clear(uint32_t first, uint32_t count) const noexcept {
        while (count) entries[first + --count] = 0;
    }

    void guard(uint32_t page, uint64_t address) const noexcept {
        entries[page] = valid | static_cast<uint32_t>(address / unit);
    }

    template<class Next>
    bool populate(PageRange reservation, uint64_t length, Next next) const noexcept {
        struct Context {
            Next &next;
            const PageTable &table;
        } context{next, *this};
        return pectin_gpu_populate(reservation, length, &context,
            [](void *ctx, uint64_t offset) noexcept {
                return static_cast<Context *>(ctx)->next(offset);
            },
            [](void *ctx, uint32_t first, uint32_t count, uint32_t entry) noexcept {
                const auto &table = static_cast<Context *>(ctx)->table;
                if (!entry) return table.clear(first, count);
                for (uint32_t i = 0; i < count; ++i) table.entries[first + i] = entry + i;
            });
    }
};

class BufferUse {
public:
    [[nodiscard]] bool pin() noexcept { return pectin_gpu_pin(&state); }
    [[nodiscard]] bool unpin() noexcept { return pectin_gpu_unpin(&state); }
    [[nodiscard]] bool release() noexcept { return pectin_gpu_release(&state); }
    bool released() const noexcept { return state.released; }
    uint8_t users() const noexcept { return state.users; }

private:
    UseState state;
};

} // namespace pectin::v3d
