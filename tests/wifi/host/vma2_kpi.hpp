#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>

struct IOService;
struct IOSimpleLock;
struct OSObject;

// Stands in for the kernel interfaces in host tests. Time advances only when the code waits or uses the bus.
namespace pectin {

inline uint64_t test_clock_us = 0;

struct IoMapping {};
struct MmioRegion;

template <class... Args> void klog(const char *, Args...) noexcept {}
inline uint64_t now_usec() noexcept { return test_clock_us; }
inline void mem_zero(void *bytes, size_t count) noexcept { std::memset(bytes, 0, count); }
inline void mem_copy(void *to, const void *from, size_t count) noexcept { std::memcpy(to, from, count); }
inline void udelay(unsigned us) noexcept { test_clock_us += us; }
inline void kpi_IOSleep(unsigned ms) noexcept { test_clock_us += ms * 1000u; }
inline void *kpi_IOMallocData(size_t count) noexcept { return std::malloc(count); }
inline void kpi_IOFreeData(void *bytes, size_t) noexcept { std::free(bytes); }
inline void kpi_clock_get_uptime(uint64_t *now) noexcept { *now = test_clock_us; }
inline void kpi_nanoseconds_to_absolutetime(uint64_t ns, uint64_t *absolute) noexcept { *absolute = ns / 1000u; }

} // namespace pectin
