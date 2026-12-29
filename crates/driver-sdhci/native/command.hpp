#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci::command {

enum Register : uint32_t {
    block = 0x04, argument = 0x08, issue = 0x0c, response = 0x10,
    data = 0x20, present = 0x24, interrupt = 0x30
};
enum Event : uint32_t { complete = 1, finished = 2, readable = 32, error = 0x8000 };
constexpr uint64_t timeout = 100000, busy_timeout = 500000, block_timeout = 1000000;

using Write = void (*)(void *, uint32_t, uint32_t) noexcept;

struct Callbacks {
    void *context;
    Write write;
    bool (*available)(void *, unsigned) noexcept;
    uint32_t (*poll)(void *, Event, uint64_t, unsigned) noexcept;
    void (*recover)(void *) noexcept;
    void (*inhibited)(void *, unsigned) noexcept;
    void (*busy_expired)(void *, unsigned) noexcept;
    void (*receive)(void *, uint8_t *, unsigned) noexcept;
    uint32_t (*read)(void *, uint32_t) noexcept;
};

static_assert(sizeof(Callbacks) == 72 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, write) == 8);
static_assert(offsetof(Callbacks, available) == 16 && offsetof(Callbacks, poll) == 24);
static_assert(offsetof(Callbacks, recover) == 32 && offsetof(Callbacks, inhibited) == 40);
static_assert(offsetof(Callbacks, busy_expired) == 48 && offsetof(Callbacks, receive) == 56);
static_assert(offsetof(Callbacks, read) == 64);

// Only the synchronous callback borrows the current command's result.
template<class Port>
constexpr Callbacks callbacks(Port &port) {
    return {
        &port,
        [](void *p, uint32_t offset, uint32_t value) noexcept { static_cast<Port *>(p)->wr32(offset, value); },
        [](void *p, unsigned mask) noexcept { return static_cast<Port *>(p)->available(mask); },
        [](void *p, Event event, uint64_t budget, unsigned spins) noexcept {
            return static_cast<Port *>(p)->poll(event, budget, spins);
        },
        [](void *p) noexcept { static_cast<Port *>(p)->recover(); },
        [](void *p, unsigned index) noexcept { static_cast<Port *>(p)->inhibited(index); },
        [](void *p, unsigned index) noexcept { static_cast<Port *>(p)->busy_expired(index); },
        [](void *p, uint8_t *bytes, unsigned count) noexcept { static_cast<Port *>(p)->receive(bytes, count); },
        [](void *p, uint32_t offset) noexcept { return static_cast<Port *>(p)->rd32(offset); },
    };
}

} // namespace pectin::sdhci::command
