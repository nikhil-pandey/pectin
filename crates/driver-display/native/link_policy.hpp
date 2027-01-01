// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
namespace hdmi_kms::calc { struct LaneDrive; }
namespace timing_program { struct Request; struct Image; }
namespace link_synthesis { struct Plan; }
namespace avi_image { struct Image; }
namespace hvs_layout { struct Channel; }
namespace plane_program { template<size_t N> struct Image; }

namespace display_link {
struct PlaneRequest {
    uint64_t address;
    uint32_t width, height, stride, context, port;
    bool later, ten_bits;
};
struct Storage {
    uint64_t address;
    uint32_t stride, slot;
    uint16_t height;
};
struct Rates {
    uint32_t first, second, third;
};
struct Phy {
    const void *phy, *rate;
    void (*write)(const void *, uint32_t offset, uint32_t value) noexcept;
    bool (*read)(const void *, uint32_t offset, uint32_t *value) noexcept;
    void (*delay_us)(uint32_t) noexcept;
    void (*sleep_ms)(uint32_t) noexcept;
};

static_assert(sizeof(Phy) == 48 && alignof(Phy) == 8);
static_assert(offsetof(Phy, phy) == 0 && offsetof(Phy, rate) == 8);
static_assert(offsetof(Phy, write) == 16 && offsetof(Phy, read) == 24);
static_assert(offsetof(Phy, delay_us) == 32 && offsetof(Phy, sleep_ms) == 40);
static_assert(sizeof(PlaneRequest) == 32 && alignof(PlaneRequest) == 8);
static_assert(offsetof(PlaneRequest, width) == 8 && offsetof(PlaneRequest, height) == 12);
static_assert(offsetof(PlaneRequest, stride) == 16 && offsetof(PlaneRequest, context) == 20);
static_assert(offsetof(PlaneRequest, port) == 24 && offsetof(PlaneRequest, later) == 28 &&
              offsetof(PlaneRequest, ten_bits) == 29);
static_assert(sizeof(Storage) == 24 && alignof(Storage) == 8);
static_assert(offsetof(Storage, stride) == 8 && offsetof(Storage, slot) == 12 && offsetof(Storage, height) == 16);
static_assert(sizeof(Rates) == 12 && alignof(Rates) == 4);
static_assert(offsetof(Rates, second) == 4 && offsetof(Rates, third) == 8);
} // namespace display_link

// All requests and images are borrowed synchronously. Failed builders leave
// the destination unchanged. The clock planner signals failure via divider 0.
extern "C" {
uint32_t pectin_display_classify(uint64_t hz) noexcept;
bool pectin_display_permits(uint32_t hz, uint32_t limit_millions, bool scdc) noexcept;
void pectin_display_make_plan(uint32_t hz, link_synthesis::Plan*) noexcept;
// Under the HDMI lock, pass a null plan for shutdown. The read callback
// checks the PHY mapping immediately before sampling the pulse register.
bool pectin_display_phy(const display_link::Phy*, const link_synthesis::Plan*,
                        const hdmi_kms::calc::LaneDrive (*)[3], const uint32_t (*)[9]) noexcept;
bool pectin_display_raster(const timing_program::Request*, uint64_t address, uint32_t stride,
                           timing_program::Image*) noexcept;
uint32_t pectin_display_startup(uint32_t old, bool hpositive, bool vpositive) noexcept;
bool pectin_display_avi(uint16_t width, uint16_t height, uint8_t vic, bool hdr, avi_image::Image*) noexcept;
void pectin_display_channel(bool later, uint32_t index, hvs_layout::Channel*) noexcept;
bool pectin_display_plane(const display_link::PlaneRequest*, plane_program::Image<10>*) noexcept;
bool pectin_display_storage_fits(display_link::Storage) noexcept;
bool pectin_display_separate(display_link::Storage, display_link::Storage) noexcept;
display_link::Rates pectin_display_clock_floor(uint32_t target, uint32_t peer, bool paired) noexcept;
display_link::Rates pectin_display_clock_request(uint32_t target, uint32_t peer, uint32_t m2mc,
                                                uint32_t disp, bool firmware, display_link::Rates floor) noexcept;
uint8_t pectin_display_clock_status(uint8_t index, uint32_t hz, uint32_t minimum,
                                    uint32_t first_max, uint32_t third_max) noexcept;
}
} // namespace pectin
