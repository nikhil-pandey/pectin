#pragma once
#include "designware.hpp"
#include <stddef.h>

namespace pectin::i2c {

enum class Result : int32_t { success, noDevice, failed };
struct Transfer {
    Result status;
    uint32_t hz, count;
};
struct NoWait {
    void operator()(uint32_t, uint64_t) const noexcept {}
};

struct Callbacks {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint64_t (*time)(void *, uint64_t) noexcept;
    void (*wait)(void *, uint32_t, uint64_t) noexcept;
};

static_assert(sizeof(Result) == 4 && static_cast<int32_t>(Result::failed) == 2);
static_assert(sizeof(Transfer) == 12 && alignof(Transfer) == 4);
static_assert(offsetof(Transfer, status) == 0 && offsetof(Transfer, hz) == 4);
static_assert(offsetof(Transfer, count) == 8);
static_assert(sizeof(Callbacks) == 40 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, read) == 8);
static_assert(offsetof(Callbacks, write) == 16 && offsetof(Callbacks, time) == 24);
static_assert(offsetof(Callbacks, wait) == 32);

extern "C" Transfer pectin_i2c_transfer(const Callbacks *, uint32_t clock, uint32_t rate,
                                       uint32_t address, const uint8_t *tx, uint32_t writes,
                                       uint8_t *rx, uint32_t reads) noexcept;

// The caller owns the bus lock and separate request and reply buffers.
// All callbacks run synchronously while the stack context is live.
template<class IO, class Time, class Wait>
Transfer transferResult(IO &io, Time now, uint32_t clock, uint32_t rate,
                        uint32_t address, const uint8_t *tx, unsigned writes,
                        uint8_t *rx, unsigned reads, Wait wait) {
    struct Context { IO &io; Time &now; Wait &wait; } context{io, now, wait};
    const Callbacks callbacks{
        &context,
        [](void *ctx, uint32_t reg) noexcept -> uint32_t {
            return static_cast<Context *>(ctx)->io.rd32(reg);
        },
        [](void *ctx, uint32_t reg, uint32_t value) noexcept {
            static_cast<Context *>(ctx)->io.wr32(reg, value);
        },
        [](void *ctx, uint64_t delta) noexcept -> uint64_t {
            // Deadlines wrap at the width of the caller's clock.
            auto ticks = static_cast<Context *>(ctx)->now();
            return static_cast<decltype(ticks)>(ticks + delta);
        },
        [](void *ctx, uint32_t mask, uint64_t remaining) noexcept {
            static_cast<Context *>(ctx)->wait(mask, remaining);
        },
    };
    return pectin_i2c_transfer(&callbacks, clock, rate, address, tx, writes, rx, reads);
}

// The original transaction comparison observes only the status.
template<class IO, class Time, class Wait = NoWait>
Result transfer(IO &io, Time now, uint32_t clock, uint32_t rate,
                uint32_t address, const uint8_t *tx, unsigned writes,
                uint8_t *rx, unsigned reads, Wait wait = Wait{}) {
    return transferResult(io, now, clock, rate, address, tx, writes, rx, reads, wait).status;
}

} // namespace pectin::i2c
