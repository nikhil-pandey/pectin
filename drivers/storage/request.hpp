#pragma once
#include "vma2_kpi.hpp"
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-storage/native/storage.hpp"
#endif

namespace pectin::storage {

// The physical address at an offset into a request's buffer, and how many bytes are contiguous from there.
// The buffer can be an IOSubMemoryDescriptor, so call its own method. Without kIOMemoryMapperNone, that one
// panics. From Project Malum: https://github.com/Cam396/ProjectMalum/commit/0b2264c
inline uint64_t segment(IOMemoryDescriptor *buffer, IOByteCount offset, IOByteCount *length) noexcept {
    using GetSegment = uint64_t (*)(IOMemoryDescriptor *, IOByteCount, IOByteCount *, IOOptionBits);
    constexpr IOOptionBits kIOMemoryMapperNone = 0x800u;
    void *const *methods = *reinterpret_cast<void *const *const *>(buffer);
    const auto get = reinterpret_cast<GetSegment>(methods[kpi::kSlotMdGetPhysicalSegment]);
    return get(buffer, offset, length, kIOMemoryMapperNone);
}

#ifdef PECTIN_CPP_REFERENCE
// Whether a disk may transfer straight to or from this address. The controllers don't see the CPU's cache, so
// a read must not share a cache line with other data. Writes need 4-byte alignment. From Project Malum:
// https://github.com/Cam396/ProjectMalum/commit/783248d and https://github.com/Cam396/ProjectMalum/commit/db7da2c
constexpr bool direct(uint64_t address, bool is_write) noexcept {
    return !(address & (is_write ? 3u : 63u));
}
#endif

} // namespace pectin::storage
