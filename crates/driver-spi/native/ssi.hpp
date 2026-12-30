#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::spi {

struct Rates {
    uint32_t source, requested, maximum;
};
enum class StatusCode : uint32_t { success, badArgument, failed };
struct Transfer {
    StatusCode status;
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
    void (*select)(void *, bool) noexcept;
};

static_assert(sizeof(Rates) == 12 && alignof(Rates) == 4);
static_assert(offsetof(Rates, source) == 0 && offsetof(Rates, requested) == 4);
static_assert(offsetof(Rates, maximum) == 8);
static_assert(sizeof(StatusCode) == 4 && static_cast<uint32_t>(StatusCode::failed) == 2);
static_assert(sizeof(Transfer) == 12 && alignof(Transfer) == 4);
static_assert(offsetof(Transfer, status) == 0 && offsetof(Transfer, hz) == 4);
static_assert(offsetof(Transfer, count) == 8);
static_assert(sizeof(Callbacks) == 48 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, read) == 8);
static_assert(offsetof(Callbacks, write) == 16 && offsetof(Callbacks, time) == 24);
static_assert(offsetof(Callbacks, wait) == 32 && offsetof(Callbacks, select) == 40);

extern "C" {
Transfer pectin_spi_exchange(const Callbacks *, Rates rates, uint32_t mode, uint32_t cs,
                             const uint8_t *tx, uint8_t *rx, uint32_t count) noexcept;
}

// The caller owns the bus lock and separate request and reply buffers.
// All callbacks run synchronously while the stack context is live.
template<class IO, class Time, class Select, class Wait>
Transfer exchangeResult(IO &io, Time now, Select select, Rates rates, unsigned mode, unsigned cs,
                        const uint8_t *tx, uint8_t *rx, unsigned count, Wait wait) {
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
    return pectin_spi_exchange(&callbacks, rates, mode, cs, tx, rx, count);
}

// The standalone SSI comparison has no firmware limit and checks only success.
template<class IO, class Time, class Select, class Wait = NoWait>
bool exchange(IO &io, Time now, Select select, uint32_t source, uint32_t limit,
              unsigned mode, unsigned cs, const uint8_t *tx, uint8_t *rx, unsigned count,
              Wait wait = Wait{}) {
    const auto result = exchangeResult(io, now, select, {source, limit, limit}, mode, cs, tx, rx, count, wait);
    return result.status == StatusCode::success;
}

} // namespace pectin::spi
