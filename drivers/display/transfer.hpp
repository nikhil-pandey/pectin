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
};
static_assert(sizeof(CopyResult) == 1 && alignof(CopyResult) == 1);
static_assert(uint8_t(CopyResult::Done) == 0 && uint8_t(CopyResult::Fault) == 1);
static_assert(uint8_t(CopyResult::InvalidTarget) == 2 && uint8_t(CopyResult::NoSurface) == 3);
static_assert(uint8_t(CopyResult::Unsupported) == 4 && uint8_t(CopyResult::NoConversion) == 5);
static_assert(uint8_t(CopyResult::Mapping) == 6);
static_assert(sizeof(CopyTiming) == 16 && offsetof(CopyTiming, buffers_us) == 8);
static_assert(sizeof(RejectionStats) == 88 && alignof(RejectionStats) == 8);
static_assert(offsetof(RejectionStats, before_acquire) == 40 && offsetof(RejectionStats, resolve_us) == 80);

static_assert(sizeof(Raster) == 12 && alignof(Raster) == 4 && offsetof(Raster, pitch) == 8);

} // namespace pectin::display
