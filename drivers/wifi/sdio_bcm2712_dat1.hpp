#pragma once

#include "sdio_bcm2712.hpp"

namespace pectin::sdio {

// Mirrored by crates/driver-wifi/src/dat1_ffi.rs. The interrupt handler
// shares only the filter. The worker owns registration and all card I/O.
struct Dat1Filter {
    IOSimpleLock *lock{};
    const IoMapping *controller{};
    uint32_t count{};
    bool pending{};
    bool armed{};
};

struct Dat1Registration {
    IOService *nub{};
    uint8_t original{};
    uint8_t busy{};
    bool registered{};
    bool relay_armed{};
    bool changed{};
};

static_assert(sizeof(Dat1Filter) == 24 && alignof(Dat1Filter) == 8);
static_assert(offsetof(Dat1Filter, lock) == 0 && offsetof(Dat1Filter, controller) == 8);
static_assert(offsetof(Dat1Filter, count) == 16 && offsetof(Dat1Filter, pending) == 20);
static_assert(offsetof(Dat1Filter, armed) == 21);
static_assert(sizeof(Dat1Registration) == 16 && alignof(Dat1Registration) == 8);
static_assert(offsetof(Dat1Registration, nub) == 0 && offsetof(Dat1Registration, original) == 8);
static_assert(offsetof(Dat1Registration, busy) == 9 && offsetof(Dat1Registration, registered) == 10);
static_assert(offsetof(Dat1Registration, relay_armed) == 11 && offsetof(Dat1Registration, changed) == 12);

extern "C" {
bool pectin_wifi_dat1_start(Dat1Filter *, Dat1Registration *, HostStorage *, const IoMapping *) noexcept;
void pectin_wifi_dat1_release(Dat1Filter *, const Dat1Registration *, HostStorage *) noexcept;
void pectin_wifi_dat1_pause(Dat1Filter *) noexcept;
bool pectin_wifi_dat1_rearm(Dat1Filter *, Dat1Registration *, HostStorage *, bool) noexcept;
bool pectin_wifi_dat1_wait(Dat1Filter *, uint64_t) noexcept;
void pectin_wifi_dat1_wake(Dat1Filter *) noexcept;
}

// The worker lends the registration separately from the shared filter
// while a scan waits for firmware events.
struct Dat1View {
    const Dat1Filter *filter;
    Dat1Registration *registration;
};
static_assert(sizeof(Dat1View) == 16 && alignof(Dat1View) == 8);
static_assert(offsetof(Dat1View, filter) == 0 && offsetof(Dat1View, registration) == 8);

class Dat1Interrupt {
public:
    explicit Dat1Interrupt(Bcm2712Host &host) noexcept : host_(host) {}
    ~Dat1Interrupt() { pectin_wifi_dat1_release(&filter_, &registration_, &host_.state_); }
    Dat1Interrupt(const Dat1Interrupt &) = delete;
    Dat1Interrupt &operator=(const Dat1Interrupt &) = delete;

    Dat1View view() noexcept { return {&filter_, &registration_}; }
    bool start() noexcept {
        return pectin_wifi_dat1_start(&filter_, &registration_, &host_.state_, &host_.controller_);
    }
    bool rearm_after_drain() noexcept {
        return pectin_wifi_dat1_rearm(&filter_, &registration_, &host_.state_, false);
    }
    void pause() noexcept { pectin_wifi_dat1_pause(&filter_); }
    bool resume() noexcept { return pectin_wifi_dat1_rearm(&filter_, &registration_, &host_.state_, true); }
    void note_progress() noexcept { registration_.busy = 0; }
    bool wait(uint64_t deadline_abs) noexcept { return pectin_wifi_dat1_wait(&filter_, deadline_abs); }
    void wake() noexcept { pectin_wifi_dat1_wake(&filter_); }
    unsigned count() const noexcept { return __atomic_load_n(&filter_.count, __ATOMIC_RELAXED); }

private:
    Bcm2712Host &host_;
    Dat1Filter filter_{};
    Dat1Registration registration_{};
};

} // namespace pectin::sdio
