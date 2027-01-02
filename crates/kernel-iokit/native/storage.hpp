// SPDX-License-Identifier: MIT
#pragma once
#include "dma.hpp"

namespace pectin::display {

using platform::StorageOps;
using platform::kStorageOps;
struct ScanoutStorage;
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
