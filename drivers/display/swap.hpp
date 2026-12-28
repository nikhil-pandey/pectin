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

#ifdef PECTIN_RUST_DISPLAY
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
#else
    void held_swap(bool drawing_same_surface) noexcept {
        if (drawing_same_surface) {
            early_swap = true;
            __atomic_fetch_add(&stats.early, 1ULL, __ATOMIC_RELAXED);
        } else {
            __atomic_fetch_add(&stats.other_held, 1ULL, __ATOMIC_RELAXED);
        }
    }

    void supersede() noexcept {
        if (early_swap) __atomic_fetch_add(&stats.early_superseded, 1ULL, __ATOMIC_RELAXED);
        __atomic_fetch_add(&stats.superseded, 1ULL, __ATOMIC_RELAXED);
    }

    void copy_attempt(bool rejected) noexcept {
        if (rejected) __atomic_fetch_add(&stats.rejected, 1ULL, __ATOMIC_RELAXED);
        else {
            __atomic_fetch_add(&stats.copies, 1ULL, __ATOMIC_RELAXED);
            invalid = true;
        }
    }

    void failed() noexcept {
        __atomic_fetch_add(&stats.failures, 1ULL, __ATOMIC_RELAXED);
        invalid = true;
    }

#endif

    // The end of a direct draw. A buffer that is given back untouched still holds what it held. One that a GPU job
    // was sent for does not count as untouched, however early that job stopped.
    void finish(bool current, DirectDraw draw) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        if (!pectin_scanout_draw_lost(current, uint32_t(draw))) return;
#else
        if (draw == DirectDraw::untouched || (current && draw == DirectDraw::drawn)) return;
#endif
        failed();
    }

#ifndef PECTIN_RUST_DISPLAY
    void expire() noexcept {
        __atomic_fetch_add(&stats.expired, 1ULL, __ATOMIC_RELAXED);
        invalid = true;
    }

    bool acquire() noexcept {
        early_swap = false;
        const bool redraw = invalid;
        invalid = false;
        return redraw;
    }
#endif
};

// How long to sleep while an armed display list is not active yet. The HVS
// reports the end of a frame and switches lists shortly after that, without
// an event of its own. A check at the interrupt is too early, and waiting for
// the next one would lose a whole frame. After an interrupt, look again in
// short steps until the vertical blank must be over.
struct FlipWait {
    static constexpr uint32_t step_us = 200, steps = 10;
    static constexpr uint64_t frame_us = 20000;
    uint32_t left = 0;

    uint64_t sleep_us(uint64_t remaining) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_sleep_us(left, remaining);
#else
        const uint64_t cap = left ? step_us : frame_us;
        return remaining < cap ? remaining : cap;
#endif
    }

    void woke(bool interrupt) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        left = pectin_scanout_woke(left, interrupt);
#else
        if (interrupt) left = steps;
        else if (left) --left;
#endif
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
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_begin(this);
#else
        if (open) return 0;
        if (++issued == 0) {
            issued = 1;
            accepted = history = 0;
        } else {
            history = static_cast<uint16_t>(history << 1);
        }
        open = true;
        return issued;
#endif
    }

    bool claim(uint64_t ticket) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_claim(this, ticket);
#else
        if (!open || ticket != issued) return false;
        open = false;
        return true;
#endif
    }

    void cancel_all() noexcept { open = false; }

    // The client may begin another swap while this one is being presented.
    void complete(uint32_t ticket) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        pectin_scanout_complete(this, ticket);
#else
        if (!ticket || ticket > issued) return;
        if (ticket > accepted) accepted = ticket;
        const uint32_t age = issued - ticket;
        if (age < 16) history = static_cast<uint16_t>(history | (1u << age));
#endif
    }

    bool ready(uint64_t ticket, uint64_t mode) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_ready(this, ticket, mode);
#else
        if (!ticket || ticket > issued || mode > UINT32_MAX) return false;
        if (mode != 0x80000000ULL && mode != 0x80000001ULL) return ticket == accepted;
        const uint32_t age = issued - static_cast<uint32_t>(ticket);
        return age < 16 && (history & (1u << age));
#endif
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
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_open(this, surface);
#else
        if (!surface || count == limit) return 0;
        if (++issued == 0) issued = 1;
        pictures[count++] = {issued, surface, 0};
        return issued;
#endif
    }

    // A swap shows the newest picture of its surface.
    bool defer(uint32_t surface, uint32_t display = 0) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_defer(this, surface, display);
#else
        for (uint32_t i = count; i-- > 0;) {
            if (pictures[i].surface != surface) continue;
            pictures[i].displays |= 1u << display;
            return true;
        }
        return false;
#endif
    }

    bool drawing(uint32_t surface) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_drawing(this, surface);
#else
        for (uint32_t i = 0; i < count; ++i)
            if (pictures[i].surface == surface) return true;
        return false;
#endif
    }

    // The displays whose swap waits for the oldest picture of a surface, which is drawn next.
    uint32_t displays(uint32_t surface) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_displays(this, surface);
#else
        for (uint32_t i = 0; i < count; ++i)
            if (pictures[i].surface == surface) return pictures[i].displays;
        return 0;
#endif
    }

    bool waiting(uint32_t ticket) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_waiting(this, ticket);
#else
        for (uint32_t i = 0; i < count; ++i)
            if (pictures[i].ticket == ticket) return pictures[i].displays != 0;
        return false;
#endif
    }

    // The picture is in place, or will never be. Which displays wait for it?
    bool close(uint32_t ticket, uint32_t &displays) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_close(this, ticket, &displays);
#else
        for (uint32_t i = 0; i < count; ++i) {
            if (pictures[i].ticket != ticket) continue;
            displays = pictures[i].displays;
            for (--count; i < count; ++i) pictures[i] = pictures[i + 1];
            return true;
        }
        return false;
#endif
    }
};

// WindowServer gives each display its own surfaces and uses them again. The
// last swaps of a surface therefore tell where its next picture goes, before
// the swap has come. A mirrored surface alternates and stays unknown.
struct SurfaceDisplays {
    static constexpr uint32_t limit = 16, certain = 3, unknown = ~0u;
    struct { uint32_t surface, display, swaps, use; } surfaces[limit];
    uint32_t clock;

    void swapped(uint32_t surface, uint32_t display) noexcept {
#ifdef PECTIN_RUST_DISPLAY
        pectin_scanout_swapped(this, surface, display);
#else
        if (!surface) return;
        auto *slot = &surfaces[0];
        for (auto &s : surfaces) {
            if (s.surface == surface) { slot = &s; break; }
            if (clock - s.use > clock - slot->use) slot = &s;
        }
        if (slot->surface != surface || slot->display != display) *slot = {surface, display, 0, 0};
        if (slot->swaps < certain) ++slot->swaps;
        slot->use = ++clock;
#endif
    }

    uint32_t find(uint32_t surface) const noexcept {
#ifdef PECTIN_RUST_DISPLAY
        return pectin_scanout_find(this, surface);
#else
        for (const auto &s : surfaces)
            if (surface && s.surface == surface) return s.swaps == certain ? s.display : unknown;
        return unknown;
#endif
    }
};

#ifdef PECTIN_RUST_DISPLAY
static_assert(sizeof(SwapReceipts) == 12 && alignof(SwapReceipts) == 4 && offsetof(SwapReceipts, open) == 10);
static_assert(sizeof(AwaitedSwaps) == 104 && alignof(AwaitedSwaps) == 4 && offsetof(AwaitedSwaps, count) == 96);
static_assert(sizeof(SurfaceDisplays) == 260 && alignof(SurfaceDisplays) == 4 && offsetof(SurfaceDisplays, clock) == 256);
#endif

} // namespace pectin::display
