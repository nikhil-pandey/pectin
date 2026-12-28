// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace edid {
struct NativeSize;
struct ExtensionTiming;
struct DetailedTiming;
using Visit = void (*)(void *, NativeSize, const ExtensionTiming *) noexcept;
extern "C" uint32_t pectin_display_block_count(uint8_t, const uint8_t *) noexcept;
extern "C" void pectin_display_display_id(const uint8_t *, void *, Visit) noexcept;
extern "C" bool pectin_display_detailed_timing(const uint8_t *, DetailedTiming *) noexcept;
}

namespace pectin::sink_caps {
struct vendor_block;
extern "C" void pectin_display_inspect_vendor(const uint8_t *, size_t, vendor_block *) noexcept;
}

namespace pectin::display::tint {
struct Light;
}

namespace pectin::display::hdr {
struct Sink;
extern "C" {
void pectin_display_hdr_sink(Sink *, const uint8_t *) noexcept;
uint32_t pectin_display_hdr_nits(uint8_t) noexcept;
void pectin_display_hdr_infoframe(uint8_t, uint32_t *) noexcept;
uint32_t pectin_display_hdr_pointer(uint32_t, uint32_t, const tint::Light *) noexcept;
uint32_t pectin_display_sdr_pointer(uint32_t, const tint::Light *) noexcept;
}
}

namespace pectin::monitor_controller {
struct Callbacks {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint64_t (*now)(void *) noexcept;
    void (*delay)(void *, uint32_t) noexcept;
};

static_assert(sizeof(Callbacks) == 40 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, read) == 8 && offsetof(Callbacks, write) == 16);
static_assert(offsetof(Callbacks, now) == 24 && offsetof(Callbacks, delay) == 32);
extern "C" bool pectin_display_read_ddc(const Callbacks *, uint32_t, uint32_t, uint8_t *, uint32_t *) noexcept;
extern "C" bool pectin_display_write_scdc(const Callbacks *, uint8_t, uint8_t, uint32_t) noexcept;

// Both DDC calls finish while the native mapping and clock objects are live.
template <typename Region, typename Now, typename Delay>
struct Controller {
    const Region &region;
    Now &now;
    Delay &delay;

    Callbacks callbacks() noexcept {
        return {
            this,
            [](void *ctx, uint32_t reg) noexcept { return static_cast<Controller *>(ctx)->region.rd32(reg); },
            [](void *ctx, uint32_t reg, uint32_t value) noexcept {
                static_cast<Controller *>(ctx)->region.wr32(reg, value);
            },
            [](void *ctx) noexcept -> uint64_t { return static_cast<Controller *>(ctx)->now(); },
            [](void *ctx, uint32_t us) noexcept { static_cast<Controller *>(ctx)->delay(us); },
        };
    }
};
} // namespace pectin::monitor_controller
