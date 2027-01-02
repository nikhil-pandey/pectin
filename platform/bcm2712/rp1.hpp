#pragma once
#include <stdint.h>

namespace pectin {
struct IOService;
extern "C" uint64_t pectin_rp1_acquire_base() noexcept;
extern "C" uint64_t pectin_rp1_base() noexcept;
extern "C" IOService *pectin_rp1_provider() noexcept;
namespace rp1 {
// The firmware has already enumerated the single endpoint on PCIe2.
// All consumers use its translated BAR1, including the USB root path.
inline uint64_t base() noexcept { return pectin_rp1_base(); }
inline IOService *provider() noexcept { return pectin_rp1_provider(); }
} // namespace rp1
} // namespace pectin
