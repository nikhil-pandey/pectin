#pragma once

#include "vma2_kpi.hpp"

// Stands in for platform/bcm2712/platform.hpp in host tests.
namespace pectin::platform {

struct UncachedDmaRegion {
    uint64_t phys = 0;
    bool alloc(size_t, size_t) noexcept { return false; } // Transfers use the data port.
    void release() noexcept {}
    template <typename T> T *as() const noexcept { return nullptr; }
};

inline void dsb_st() noexcept {}
inline void dsb_ld() noexcept {}

} // namespace pectin::platform
