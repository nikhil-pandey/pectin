#pragma once
#include "../../crates/driver-display/native/scanout_policy.hpp"
#include <stdint.h>

namespace pectin::display {

// Reasons describe the first point where a display copy became impossible.
// Only Done and Fault may have written to the destination.
enum class CopyResult : uint8_t {
    Done, Fault, InvalidTarget, NoSurface, Unsupported, NoConversion, Mapping
};

struct CopyTiming {
    uint64_t hardware_us, buffers_us;
};

// Layout written by the TFU, in pixels and bytes. A native flip needs no
// override to the display's fixed timing and row layout.
struct Raster {
    uint32_t width, height, pitch;

    static Raster for_copy(uint32_t w, uint32_t h, Raster output, uint32_t capacity) noexcept {
        Raster result{};
        pectin_scanout_layout(w, h, output, capacity, false, &result);
        return result;
    }

    // A picture that is drawn in the back buffer. It has to fit in the
    // display's own frame, the part of the buffer that clients have mapped.
    static Raster for_direct(uint32_t w, uint32_t h, Raster output) noexcept {
        Raster result{};
        pectin_scanout_layout(w, h, output, 0, true, &result);
        return result;
    }

    bool scaled(Raster output) const noexcept {
        return pectin_scanout_scaled(*this, output);
    }
};

struct RejectionStats {
    uint64_t invalid, missing, unsupported, unconverted, mapping, before_acquire;
    uint64_t present_us, acquire_us, hardware_us, buffers_us, resolve_us;

    RejectionStats snapshot() const noexcept {
        auto read = [](const uint64_t &n) { return __atomic_load_n(&n, __ATOMIC_RELAXED); };
        return {read(invalid), read(missing), read(unsupported), read(unconverted), read(mapping), read(before_acquire),
                read(present_us), read(acquire_us), read(hardware_us), read(buffers_us), read(resolve_us)};
    }

    // Only failed preparations contribute time. The three copy stages
    // partition the measured call, including the cost of releasing locks.
    void record(CopyResult why, uint64_t present, uint64_t acquire,
                CopyTiming waits, uint64_t total) noexcept {
        auto add = [](uint64_t &n, uint64_t v) { __atomic_fetch_add(&n, v, __ATOMIC_RELAXED); };
        switch (why) {
            case CopyResult::InvalidTarget: add(invalid, 1); break;
            case CopyResult::NoSurface: add(missing, 1); break;
            case CopyResult::Unsupported: add(unsupported, 1); break;
            case CopyResult::NoConversion: add(unconverted, 1); break;
            case CopyResult::Mapping: add(mapping, 1); break;
            case CopyResult::Done:
            case CopyResult::Fault: return;
        }
        add(present_us, present);
        add(acquire_us, acquire);
        add(hardware_us, waits.hardware_us);
        add(buffers_us, waits.buffers_us);
        const auto resolved = pectin_scanout_resolve_us(waits.hardware_us, waits.buffers_us, total);
        if (resolved) add(resolve_us, resolved);
    }
};

static_assert(sizeof(Raster) == 12 && alignof(Raster) == 4 && offsetof(Raster, pitch) == 8);

} // namespace pectin::display
