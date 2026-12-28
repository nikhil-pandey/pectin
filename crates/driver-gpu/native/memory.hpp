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

static_assert(sizeof(PageRange) == 8 && alignof(PageRange) == 4 && offsetof(PageRange, end) == 4);
static_assert(sizeof(ArenaState) == 12 && alignof(ArenaState) == 4);
static_assert(offsetof(ArenaState, frontier) == 4 && offsetof(ArenaState, lost) == 8);
static_assert(sizeof(PhysicalRun) == 16 && alignof(PhysicalRun) == 8 && offsetof(PhysicalRun, bytes) == 8);
static_assert(sizeof(UseState) == 2 && alignof(UseState) == 1 && offsetof(UseState, released) == 1);
static_assert(alignof(PectinClJob) == 4 && offsetof(PectinClJob, bcl_end) == 4);
static_assert(offsetof(PectinClJob, rcl_start) == 8 && offsetof(PectinClJob, rcl_end) == 12);
static_assert(offsetof(PectinClJob, qms) == 20 && offsetof(PectinClJob, qts) == 24);

extern "C" {
PageRange pectin_gpu_take_pages(ArenaState *, PageRange *, uint32_t pages, uint32_t limit) noexcept;
void pectin_gpu_give_pages(ArenaState *, PageRange *, PageRange, uint32_t capacity) noexcept;
bool pectin_gpu_populate(PageRange, uint64_t length, void *context,
                         PhysicalRun (*next)(void *, uint64_t) noexcept,
                         void (*write)(void *, uint32_t, uint32_t, uint32_t) noexcept) noexcept;
uint16_t pectin_gpu_lookup(const uint16_t *, uint64_t address, uint64_t bytes, uint32_t slots) noexcept;
bool pectin_gpu_contains(uint32_t base, uint64_t size, uint64_t address, uint64_t bytes) noexcept;
bool pectin_gpu_command_spans(const PectinClJob *, void *context,
                              bool (*contains)(void *, uint32_t, uint32_t) noexcept) noexcept;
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

template<uint32_t Slots, class Buffer>
Buffer *resolve_buffer(const uint16_t *entries, Buffer *buffers, uint64_t address, uint64_t bytes) noexcept {
    const auto token = pectin_gpu_lookup(entries, address, bytes, Slots);
    if (!token) return nullptr;
    auto &buffer = buffers[token - 1];
    if (!buffer.used || !pectin_gpu_contains(buffer.gpu_va, buffer.size_bytes, address, bytes)) return nullptr;
    return &buffer;
}

template<class Contains>
bool command_spans(const PectinClJob &commands, Contains contains) noexcept {
    return pectin_gpu_command_spans(&commands, &contains,
        [](void *ctx, uint32_t address, uint32_t bytes) noexcept {
            return (*static_cast<Contains *>(ctx))(address, bytes);
        });
}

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
