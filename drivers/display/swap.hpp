#pragma once
#include <stdint.h>
#include "display_bcm2712.hpp"

namespace pectin::display {

// Only the display's presentation lock may update this history. A rejected
// transfer never got as far as the GPU. It cannot change either buffer or
// repair an earlier loss. Once submitted, even a failed copy can leave pixels.
struct ConversionHistory {
    PresentationStats stats{};
    bool invalid = true;
    bool early_swap = false;

    // The periodic stats reader runs on the sensor thread. It must not
    // wait on a transfer holding present_lock. Each total stands alone.
    PresentationStats snapshot() const noexcept {
        return {__atomic_load_n(&stats.rejected, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.copies, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.failures, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.expired, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.superseded, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.early, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.early_superseded, __ATOMIC_RELAXED),
                __atomic_load_n(&stats.other_held, __ATOMIC_RELAXED),
                stats.rejection.snapshot()};
    }

    void reject_before_acquire(uint64_t present, CopyTiming waits, uint64_t elapsed) noexcept {
        __atomic_fetch_add(&stats.rejection.before_acquire, 1ULL, __ATOMIC_RELAXED);
        stats.rejection.record(CopyResult::NoConversion, present, 0, waits, elapsed);
        copy_attempt(true);
    }

    // Only the presentation thread owns the flags. Keep the independently
    // sampled atomic totals out of the Rust borrow.
    bool update(ConversionEvent event, uint64_t *counter = nullptr) noexcept {
        const auto change = pectin_scanout_conversion(event, invalid, early_swap);
        invalid = change.invalid;
        early_swap = change.early_swap;
        if (change.early_superseded) __atomic_fetch_add(&stats.early_superseded, 1ULL, __ATOMIC_RELAXED);
        if (counter) __atomic_fetch_add(counter, 1ULL, __ATOMIC_RELAXED);
        return change.redraw;
    }

    void held_swap(bool drawing_same_surface) noexcept {
        if (drawing_same_surface) update(ConversionEvent::Early, &stats.early);
        else update(ConversionEvent::OtherHeld, &stats.other_held);
    }

    void supersede() noexcept { update(ConversionEvent::Superseded, &stats.superseded); }

    void copy_attempt(bool rejected) noexcept {
        if (rejected) update(ConversionEvent::Rejected, &stats.rejected);
        else update(ConversionEvent::Copied, &stats.copies);
    }

    void failed() noexcept { update(ConversionEvent::Failed, &stats.failures); }
    void expire() noexcept { update(ConversionEvent::Expired, &stats.expired); }
    bool acquire() noexcept { return update(ConversionEvent::Acquire); }

    // The end of a direct draw. A buffer that is given back untouched still holds what it held. One that a GPU job
    // was sent for does not count as untouched, however early that job stopped.
    void finish(bool current, DirectDraw draw) noexcept {
        if (!pectin_scanout_draw_lost(current, uint32_t(draw))) return;
        failed();
    }
};

// How long to sleep while an armed display list is not active yet. The HVS
// reports the end of a frame and switches lists shortly after that, without
// an event of its own. A check at the interrupt is too early, and waiting for
// the next one would lose a whole frame. After an interrupt, look again in
// short steps until the vertical blank must be over.
struct FlipWait {
    uint32_t left = 0;

    uint64_t sleep_us(uint64_t remaining) const noexcept {
        return pectin_scanout_sleep_us(left, remaining);
    }

    void woke(bool interrupt) noexcept {
        left = pectin_scanout_woke(left, interrupt);
    }
};

// The framebuffer client serializes begin, submit, poll and cancellation.
// These are submission receipts. Hardware scanout has a separate lifetime.
// Each new request ages the history, including requests later cancelled.
struct SwapReceipts {
    uint32_t issued, accepted;
    uint16_t history;
    bool open;

    uint32_t begin() noexcept {
        return pectin_scanout_begin(this);
    }

    bool claim(uint64_t ticket) noexcept {
        return pectin_scanout_claim(this, ticket);
    }

    constexpr void cancel_all() noexcept { open = false; }

    // The client may begin another swap while this one is being presented.
    void complete(uint32_t ticket) noexcept {
        pectin_scanout_complete(this, ticket);
    }

    bool ready(uint64_t ticket, uint64_t mode) const noexcept {
        return pectin_scanout_ready(this, ticket, mode);
    }
};

// Pictures that WindowServer's driver has recorded but not drawn yet. Their
// swap can arrive first. It is accepted, and carried out when the driver
// closes the picture's ticket.
struct AwaitedSwaps {
    static constexpr uint32_t limit = 8;
    struct { uint32_t ticket, surface, displays; } pictures[limit];   // displays: one bit for each that swapped
    uint32_t count, issued;

    // 0: no room, the driver has to draw before WindowServer can go on.
    uint32_t open(uint32_t surface) noexcept {
        return pectin_scanout_open(this, surface);
    }

    // A swap shows the newest picture of its surface.
    bool defer(uint32_t surface, uint32_t display = 0) noexcept {
        return pectin_scanout_defer(this, surface, display);
    }

    // The displays whose swap waits for the oldest picture of a surface, which is drawn next.
    uint32_t displays(uint32_t surface) const noexcept {
        return pectin_scanout_displays(this, surface);
    }

    bool waiting(uint32_t ticket) const noexcept {
        return pectin_scanout_waiting(this, ticket);
    }

    // The picture is in place, or will never be. Which displays wait for it?
    bool close(uint32_t ticket, uint32_t &displays) noexcept {
        return pectin_scanout_close(this, ticket, &displays);
    }
};

// WindowServer gives each display its own surfaces and uses them again. The
// last swaps of a surface therefore tell where its next picture goes, before
// the swap has come. A mirrored surface alternates and stays unknown.
struct SurfaceDisplays {
    static constexpr uint32_t limit = 16;
    struct { uint32_t surface, display, swaps, use; } surfaces[limit];
    uint32_t clock;

    void swapped(uint32_t surface, uint32_t display) noexcept {
        pectin_scanout_swapped(this, surface, display);
    }

    uint32_t find(uint32_t surface) const noexcept {
        return pectin_scanout_find(this, surface);
    }
};

static_assert(sizeof(SwapReceipts) == 12 && alignof(SwapReceipts) == 4 && offsetof(SwapReceipts, open) == 10);
static_assert([] {
    SwapReceipts swaps{4, 3, 1, true};
    swaps.cancel_all();
    return !swaps.open && swaps.issued == 4 && swaps.accepted == 3 && swaps.history == 1;
}());
static_assert(sizeof(AwaitedSwaps) == 104 && alignof(AwaitedSwaps) == 4 && offsetof(AwaitedSwaps, count) == 96);
static_assert(sizeof(SurfaceDisplays) == 260 && alignof(SurfaceDisplays) == 4 && offsetof(SurfaceDisplays, clock) == 256);

} // namespace pectin::display
