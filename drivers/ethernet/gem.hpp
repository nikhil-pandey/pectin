#pragma once

#include <stdint.h>
#include "../../crates/driver-ethernet/native/ethernet_policy.hpp"

namespace pectin::eth::gem {

// GEM in 64-bit address mode, with no extended timestamp words.
struct alignas(16) Descriptor {
    volatile uint32_t low, status, high, reserved;
};
static_assert(sizeof(Descriptor) == 16 && alignof(Descriptor) == 16);
static_assert(offsetof(Descriptor, low) == 0 && offsetof(Descriptor, status) == 4);
static_assert(offsetof(Descriptor, high) == 8 && offsetof(Descriptor, reserved) == 12);

struct Fragment {
    uint64_t address;
    uint32_t bytes;
};
static_assert(sizeof(Fragment) == 16 && alignof(Fragment) == 8);
static_assert(offsetof(Fragment, address) == 0 && offsetof(Fragment, bytes) == 8);

constexpr uint32_t rx_owned = 1, tx_owned = 1u << 31;
constexpr unsigned header_bytes = 14;

// Queue zero has independent high and low DMA address registers.
constexpr uint32_t rx_base = 0x18, rx_upper = 0x4d4;

enum PageIndex : unsigned { receive, transmit, parked, linear, page_count };
static_assert(receive == 0 && transmit == 1 && parked == 2 && linear == 3 && page_count == 4);

template<unsigned Size>
struct Ring {
    static_assert(Size > 1 && (Size & (Size - 1)) == 0);
    static constexpr unsigned mask = Size - 1;
};

constexpr uint32_t mdc_div96 = 5u << 18;

} // namespace pectin::eth::gem
