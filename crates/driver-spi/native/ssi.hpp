#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::spi {

struct NoWait {
    void operator()(uint32_t, uint64_t) const noexcept {}
};

struct Callbacks {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint64_t (*time)(void *, uint64_t) noexcept;
    void (*wait)(void *, uint32_t, uint64_t) noexcept;
    void (*select)(void *, bool) noexcept;
};

static_assert(sizeof(Callbacks) == 48 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, read) == 8);
static_assert(offsetof(Callbacks, write) == 16 && offsetof(Callbacks, time) == 24);
static_assert(offsetof(Callbacks, wait) == 32 && offsetof(Callbacks, select) == 40);

extern "C" {
uint32_t pectin_spi_divisor(uint32_t source, uint32_t limit) noexcept;
bool pectin_spi_exchange(const Callbacks *, uint32_t source, uint32_t limit,
                         uint32_t mode, uint32_t cs, const uint8_t *tx, uint8_t *rx,
                         uint32_t count) noexcept;
}

inline uint32_t divisor(uint32_t source, uint32_t limit) {
    return pectin_spi_divisor(source, limit);
}

// The caller owns the bus lock and separate request and reply buffers.
// All callbacks run synchronously while the stack context is live.
template<class IO, class Time, class Select, class Wait = NoWait>
bool exchange(IO &io, Time now, Select select, uint32_t source, uint32_t limit,
              unsigned mode, unsigned cs, const uint8_t *tx, uint8_t *rx, unsigned count,
              Wait wait = Wait{}) {
    struct Context { IO &io; Time &now; Wait &wait; Select &select; } context{io, now, wait, select};
    const Callbacks callbacks{
        &context,
        [](void *ctx, uint32_t reg) noexcept -> uint32_t {
            return static_cast<Context *>(ctx)->io.rd32(reg);
        },
        [](void *ctx, uint32_t reg, uint32_t value) noexcept {
            static_cast<Context *>(ctx)->io.wr32(reg, value);
        },
        [](void *ctx, uint64_t delta) noexcept -> uint64_t {
            // The initial timeout uses the caller's clock width before
            // the transaction duration is added in 64 bits.
            auto ticks = static_cast<Context *>(ctx)->now();
            return static_cast<decltype(ticks)>(ticks + delta);
        },
        [](void *ctx, uint32_t mask, uint64_t remaining) noexcept {
            static_cast<Context *>(ctx)->wait(mask, remaining);
        },
        [](void *ctx, bool on) noexcept { static_cast<Context *>(ctx)->select(on); },
    };
    return pectin_spi_exchange(&callbacks, source, limit, mode, cs, tx, rx, count);
}

} // namespace pectin::spi
