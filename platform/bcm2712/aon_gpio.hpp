#pragma once
#include "vma2_kpi.hpp"

// Bank 0 of the always-on GPIO controller (gpio-brcmstb layout) has no
// set or clear registers. The SD card rails and the ACT LED share it, so
// every read-modify-write of the bank goes through one lock.
namespace pectin::aon_gpio {
inline constexpr uint64_t kPhys = 0x107d517c00ULL;
inline constexpr uint32_t kData = 0x04u, kIoDir = 0x08u; // IODIR: 1 = input

// The LED initializes this single slot before either writer is published.
// Keep the physical accessors here so both mappings retain MmioRegion barriers.
extern IOSimpleLock *shared_lock;

struct Bank {
    const MmioRegion *region;
    IOSimpleLock **lock;
    void (*acquire)(IOSimpleLock *);
    void (*release)(IOSimpleLock *);
    uint32_t (*read)(const MmioRegion *, uint32_t) noexcept;
    void (*write)(const MmioRegion *, uint32_t, uint32_t) noexcept;
};
static_assert(sizeof(Bank) == 48 && alignof(Bank) == 8);
static_assert(offsetof(Bank, region) == 0 && offsetof(Bank, lock) == 8);
static_assert(offsetof(Bank, acquire) == 16 && offsetof(Bank, release) == 24);
static_assert(offsetof(Bank, read) == 32 && offsetof(Bank, write) == 40);

constexpr Bank bank(const MmioRegion &mapped) noexcept {
    return {
        &mapped, &shared_lock, kpi_IOSimpleLockLock, kpi_IOSimpleLockUnlock,
        [](const MmioRegion *region, uint32_t reg) noexcept { return region->rd32(reg); },
        [](const MmioRegion *region, uint32_t reg, uint32_t bits) noexcept { region->wr32(reg, bits); },
    };
}
} // namespace pectin::aon_gpio
