// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace edid {
inline constexpr unsigned block_size = 128;
inline constexpr unsigned max_blocks = 4;

extern "C" uint32_t pectin_display_block_count(uint8_t, const uint8_t *) noexcept;
}

namespace pectin::display::hdr {
extern "C" {
uint32_t pectin_display_hdr_nits(uint8_t) noexcept;
void pectin_display_hdr_infoframe(uint8_t, uint32_t *) noexcept;
}
}

namespace pectin::monitor_controller {
// The controller sets both bits on a rejected transfer.
inline constexpr uint32_t done = 1u << 1;
inline constexpr uint32_t rejected = 1u << 2;
inline constexpr uint32_t format = 0x50;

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

enum class Reply : uint8_t { no_answer, edid, not_edid, unavailable };
static_assert(sizeof(Reply) == 1 && alignof(Reply) == 1);
static_assert(static_cast<uint8_t>(Reply::no_answer) == 0 && static_cast<uint8_t>(Reply::edid) == 1);
static_assert(static_cast<uint8_t>(Reply::not_edid) == 2 && static_cast<uint8_t>(Reply::unavailable) == 3);

// A null clock selects the live controller setting. A raw transaction can
// supply a preselected word and handle its own recovery.
extern "C" Reply pectin_display_read_ddc(const Callbacks *, uint32_t, const uint32_t *clock,
                                          uint8_t *, uint32_t *) noexcept;
extern "C" bool pectin_display_write_scdc(const Callbacks *, uint8_t, uint8_t, const uint32_t *clock) noexcept;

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
