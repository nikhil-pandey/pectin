// SPDX-License-Identifier: MIT
#pragma once
#include "vma2_kpi.hpp"
#include "io_sync.hpp"

namespace pectin::display {

struct ScanoutStorage;
struct StorageOps {
    decltype(&kpi_IOBufferMemoryDescriptor_withOptions) allocate;
    decltype(&kpi_IOGeneralMemoryDescriptor_prepare) prepare;
    decltype(&kpi_IOGeneralMemoryDescriptor_getPhysicalSegment) segment;
    decltype(&kpi_IOBufferMemoryDescriptor_getBytesNoCopy) mapping;
    decltype(&mem_zero) zero;
    decltype(&platform::dsb_sy) barrier;
    decltype(&kpi_IOGeneralMemoryDescriptor_complete) complete;
    decltype(&kpi_OSObject_release) release;
};
static_assert(sizeof(StorageOps) == 64 && alignof(StorageOps) == 8);
static_assert(offsetof(StorageOps, allocate) == 0 && offsetof(StorageOps, prepare) == 8);
static_assert(offsetof(StorageOps, segment) == 16 && offsetof(StorageOps, mapping) == 24);
static_assert(offsetof(StorageOps, zero) == 32 && offsetof(StorageOps, barrier) == 40);
static_assert(offsetof(StorageOps, complete) == 48 && offsetof(StorageOps, release) == 56);
static_assert(kHostPageSize == 16384 && kIODirectionInOut == 3 && kIOReturnSuccess == 0);

inline constexpr StorageOps kStorageOps{
    kpi_IOBufferMemoryDescriptor_withOptions, kpi_IOGeneralMemoryDescriptor_prepare,
    kpi_IOGeneralMemoryDescriptor_getPhysicalSegment, kpi_IOBufferMemoryDescriptor_getBytesNoCopy,
    mem_zero, platform::dsb_sy, kpi_IOGeneralMemoryDescriptor_complete, kpi_OSObject_release,
};

extern "C" bool pectin_scanout_allocate(ScanoutStorage *, const StorageOps *, size_t bytes, size_t alignment) noexcept;
extern "C" void pectin_scanout_release(ScanoutStorage *, const StorageOps *) noexcept;
extern "C" bool pectin_scanout_fits(ScanoutStorage, size_t bytes) noexcept;
extern "C" void pectin_scanout_clear(const ScanoutStorage *, const StorageOps *, size_t bytes) noexcept;

// Value-initialize with {}. The descriptor owns the only CPU mapping.
// Transfer ownership when retiring a buffer and stop scanout before release.
struct ScanoutStorage {
    IOBufferMemoryDescriptor *desc;
    uint64_t phys;
    uintptr_t pixels;
    size_t size_bytes;

    bool alloc(size_t bytes, size_t alignment) noexcept {
        return pectin_scanout_allocate(this, &kStorageOps, bytes, alignment);
    }
    void release() noexcept { pectin_scanout_release(this, &kStorageOps); }
    bool valid() const noexcept { return fits(1); }
    bool fits(size_t bytes) const noexcept { return pectin_scanout_fits(*this, bytes); }
    void clear(size_t bytes) const noexcept { pectin_scanout_clear(this, &kStorageOps, bytes); }
};
static_assert(__is_standard_layout(ScanoutStorage) && __is_trivial(ScanoutStorage));
static_assert(sizeof(ScanoutStorage) == 32 && alignof(ScanoutStorage) == 8);
static_assert(offsetof(ScanoutStorage, desc) == 0 && offsetof(ScanoutStorage, phys) == 8);
static_assert(offsetof(ScanoutStorage, pixels) == 16 && offsetof(ScanoutStorage, size_bytes) == 24);

} // namespace pectin::display
