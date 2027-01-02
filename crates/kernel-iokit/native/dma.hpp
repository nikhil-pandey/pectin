// SPDX-License-Identifier: MIT
#pragma once
#include "vma2_kpi.hpp"
#include "io_sync.hpp"

namespace pectin::platform {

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

struct UncachedDmaRegion;
struct DeviceDmaRegion;
extern "C" bool pectin_iokit_uncached_alloc(UncachedDmaRegion *, const StorageOps *, size_t, size_t) noexcept;
extern "C" void pectin_iokit_uncached_release(UncachedDmaRegion *, const StorageOps *) noexcept;
extern "C" bool pectin_iokit_device_alloc(DeviceDmaRegion *, const StorageOps *, size_t, size_t,
                                           decltype(&cpu_cache_clean_inv)) noexcept;
extern "C" void pectin_iokit_device_release(DeviceDmaRegion *, const StorageOps *) noexcept;

// Descriptor ownership moves explicitly during a display mode change.
// Callers release the retired region after the hardware stops using it.
// Keep this a plain value type with no implicit destructor.
// IOKit maps the buffer write-combined, as Apple allocates uncached DMA
// memory: the descriptor owns the only CPU mapping, normal non-cacheable
// memory. Order the CPU's accesses against the device with barriers.
struct UncachedDmaRegion {
    IOBufferMemoryDescriptor *desc{};
    uint64_t phys{};
    uintptr_t uncached_va{};
    size_t size_bytes{};

    constexpr bool valid() const noexcept { return desc && phys && uncached_va; }

    template<class Element>
    Element *as() const noexcept { return reinterpret_cast<Element *>(uncached_va); }

    void release() noexcept { pectin_iokit_uncached_release(this, &kStorageOps); }
    bool alloc(size_t bytes, size_t alignment = 4096) noexcept {
        return pectin_iokit_uncached_alloc(this, &kStorageOps, bytes, alignment);
    }
};
static_assert(sizeof(UncachedDmaRegion) == 32 && alignof(UncachedDmaRegion) == 8);
static_assert(offsetof(UncachedDmaRegion, desc) == 0 && offsetof(UncachedDmaRegion, phys) == 8);
static_assert(offsetof(UncachedDmaRegion, uncached_va) == 16 && offsetof(UncachedDmaRegion, size_bytes) == 24);

// Contiguous memory that only a device reads and writes, such as an NVMe
// host memory buffer. The CPU never accesses it after allocation, so it
// needs no uncached alias. The cached copy is zeroed and cleaned once so
// no dirty line can later be written back over device data.
struct DeviceDmaRegion {
    IOBufferMemoryDescriptor *desc{};
    uint64_t phys{};
    size_t size_bytes{};

    void release() noexcept { pectin_iokit_device_release(this, &kStorageOps); }
    bool alloc(size_t bytes, size_t alignment = 4096) noexcept {
        return pectin_iokit_device_alloc(this, &kStorageOps, bytes, alignment, cpu_cache_clean_inv);
    }
};
static_assert(sizeof(DeviceDmaRegion) == 24 && alignof(DeviceDmaRegion) == 8);
static_assert(offsetof(DeviceDmaRegion, desc) == 0 && offsetof(DeviceDmaRegion, phys) == 8);
static_assert(offsetof(DeviceDmaRegion, size_bytes) == 16);

} // namespace pectin::platform
