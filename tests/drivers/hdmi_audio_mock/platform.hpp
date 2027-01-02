// SPDX-License-Identifier: MIT
#pragma once
#define PECTIN_HDMI_AUDIO_HOST_TEST 1
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace pectin {
struct IOLock { bool held; };
inline IOLock mock_lock{};
inline bool lock_available = true;
inline IOLock *kpi_IOLockAlloc() { return lock_available ? &mock_lock : nullptr; }
inline void kpi_IOLockFree(IOLock *) { assert(false); }
inline void kpi_IOLockLock(IOLock *lock) { assert(!lock->held); lock->held = true; }
inline void kpi_IOLockUnlock(IOLock *lock) { assert(lock->held); lock->held = false; }
inline constexpr uint32_t kHostPageSize = 16384;
// Keep the physical addresses as keys for the register script.
inline uintptr_t kpi_ml_io_map(uint64_t start, uint64_t) { return start; }

struct IoMapping {
    uintptr_t base{};
    size_t bytes{};
    uint32_t rd32(uint32_t offset) const noexcept;
    void wr32(uint32_t offset, uint32_t value) const noexcept;

    uint32_t (*read)(const IoMapping *, uint32_t) noexcept =
        [](const IoMapping *region, uint32_t offset) noexcept { return region->rd32(offset); };
    void (*write)(const IoMapping *, uint32_t, uint32_t) noexcept =
        [](const IoMapping *region, uint32_t offset, uint32_t value) noexcept {
            region->wr32(offset, value);
        };
};
static_assert(sizeof(IoMapping) == 32 && alignof(IoMapping) == 8);
static_assert(offsetof(IoMapping, base) == 0 && offsetof(IoMapping, bytes) == 8);
static_assert(offsetof(IoMapping, read) == 16 && offsetof(IoMapping, write) == 24);

namespace platform {
alignas(kHostPageSize) inline uint32_t ring[64 * 192 * 8 + 8]; // Eight channels and the DMA descriptor
struct StorageOps {
    uint32_t *address;
    size_t bytes, alignment;
    uint64_t physical;
};
inline constexpr StorageOps kStorageOps{ring, sizeof(ring), kHostPageSize, 0x200000};
struct UncachedDmaRegion {
    uint64_t phys{}, uncached_va{};
    bool valid() const noexcept { return phys != 0; }
};
static_assert(sizeof(StorageOps) == 32 && alignof(StorageOps) == 8);
static_assert(offsetof(StorageOps, address) == 0 && offsetof(StorageOps, bytes) == 8);
static_assert(offsetof(StorageOps, alignment) == 16 && offsetof(StorageOps, physical) == 24);
static_assert(sizeof(UncachedDmaRegion) == 16 && alignof(UncachedDmaRegion) == 8);
static_assert(offsetof(UncachedDmaRegion, phys) == 0 && offsetof(UncachedDmaRegion, uncached_va) == 8);
inline void dsb_sy() noexcept {}
}

inline void mem_copy(void *dst, const void *src, size_t size) { std::memcpy(dst, src, size); }
inline bool kpi_PE_parse_boot_argn(const char *, void *, size_t) { return false; }
void kpi_IOSleep(uint32_t ms);
void kpi_IODelay(uint32_t us);
}
