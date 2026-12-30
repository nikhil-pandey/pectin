#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox::property {

// One channel per physical mailbox. Callbacks must run synchronously on the
// caller's thread and must neither reenter the channel nor retain any frame.
// The lock callback acquires the mailbox and returns the HEVC clock claim.
// All FIFO operations, DMA copies, barriers, failure logs and accesses to
// the aligned late-reply counter run under that lock.
struct Channel {
    bool (*ready)() noexcept;
    bool (*lock)() noexcept;
    void (*unlock)() noexcept;
    uint64_t (*now)() noexcept;
    uint32_t (*status)() noexcept;
    uint32_t (*read)() noexcept;
    void (*write)(uint32_t) noexcept;
    void (*delay)() noexcept;
    void (*wait)(uint64_t) noexcept;
    uint32_t *owed;
    uint32_t (*publish)(const uint32_t *, uint32_t) noexcept;
    void (*barrier)() noexcept;
    void (*collect)(uint32_t *, uint32_t) noexcept;
    void (*failure)(const char *, uint32_t, uint32_t) noexcept;
};

static_assert(sizeof(Channel) == 112 && alignof(Channel) == 8);
static_assert(offsetof(Channel, ready) == 0 && offsetof(Channel, lock) == 8);
static_assert(offsetof(Channel, unlock) == 16 && offsetof(Channel, now) == 24);
static_assert(offsetof(Channel, status) == 32 && offsetof(Channel, read) == 40);
static_assert(offsetof(Channel, write) == 48 && offsetof(Channel, delay) == 56);
static_assert(offsetof(Channel, wait) == 64 && offsetof(Channel, owed) == 72);
static_assert(offsetof(Channel, publish) == 80 && offsetof(Channel, barrier) == 88);
static_assert(offsetof(Channel, collect) == 96 && offsetof(Channel, failure) == 104);

} // namespace pectin::mbox::property
