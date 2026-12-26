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

// A test that reaches device registers supplies the device behind them.
struct TestDevice {
    virtual uint32_t read(uint64_t address, unsigned bytes) = 0;
    virtual void write(uint64_t address, unsigned bytes, uint32_t value) = 0;
};
inline TestDevice *test_device = nullptr;

struct MmioRegion {
    uint64_t base = 0;
    bool map(uint64_t address, uint64_t) noexcept { return (base = address) != 0; }
    uint32_t rd32(uint32_t offset) const noexcept { return test_device->read(base + offset, 4); }
    uint16_t rd16(uint32_t offset) const noexcept { return static_cast<uint16_t>(test_device->read(base + offset, 2)); }
    void wr32(uint32_t offset, uint32_t value) const noexcept { test_device->write(base + offset, 4, value); }
    void wr16(uint32_t offset, uint16_t value) const noexcept { test_device->write(base + offset, 2, value); }
};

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
