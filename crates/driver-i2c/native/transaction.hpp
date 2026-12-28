#pragma once
#include "designware.hpp"
#include <stddef.h>

namespace pectin::i2c {

enum class Result : int32_t { success, noDevice, failed };
struct NoWait {
    void operator()(uint32_t, uint64_t) const noexcept {}
};

struct Callbacks {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint64_t (*time)(void *, uint64_t) noexcept;
    void (*wait)(void *, uint32_t, uint64_t) noexcept;
    DwI2cSclTiming (*timing)(uint32_t, bool) noexcept;
};

static_assert(sizeof(Result) == 4 && static_cast<int32_t>(Result::failed) == 2);
static_assert(sizeof(Callbacks) == 48 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, read) == 8);
static_assert(offsetof(Callbacks, write) == 16 && offsetof(Callbacks, time) == 24);
static_assert(offsetof(Callbacks, wait) == 32 && offsetof(Callbacks, timing) == 40);
static_assert(sizeof(DwI2cSclTiming) == 16 && alignof(DwI2cSclTiming) == 4);
static_assert(offsetof(DwI2cSclTiming, hcnt) == 0 && offsetof(DwI2cSclTiming, lcnt) == 4);
static_assert(offsetof(DwI2cSclTiming, spklen) == 8 && offsetof(DwI2cSclTiming, sda_hold) == 12);

extern "C" Result pectin_i2c_transfer(const Callbacks *, uint32_t clock, uint32_t rate,
                                     uint32_t address, const uint8_t *tx, uint32_t writes,
                                     uint8_t *rx, uint32_t reads) noexcept;

// The caller owns the bus lock and separate request and reply buffers.
// All callbacks run synchronously while the stack context is live.
template<class IO, class Time, class Wait = NoWait>
Result transfer(IO &io, Time now, uint32_t clock, uint32_t rate,
                uint32_t address, const uint8_t *tx, unsigned writes,
                uint8_t *rx, unsigned reads, Wait wait = Wait{}) {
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
        compute_dw_i2c_timing,
    };
    return pectin_i2c_transfer(&callbacks, clock, rate, address, tx, writes, rx, reads);
}

} // namespace pectin::i2c
