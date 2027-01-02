#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

struct IOService;
struct IOSimpleLock;
struct OSObject;

// The hosted fixture supplies only the memory and log helpers still used by the native station.
namespace pectin {

struct IoMapping {};
struct MmioRegion;

template <class... Args> void klog(const char *, Args...) noexcept {}
inline void mem_zero(void *bytes, size_t count) noexcept { std::memset(bytes, 0, count); }
inline void mem_copy(void *to, const void *from, size_t count) noexcept { std::memcpy(to, from, count); }

} // namespace pectin
