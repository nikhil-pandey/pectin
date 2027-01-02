#include "platform.hpp"

#include <cassert>
#include <cstdio>

using namespace pectin;
using namespace pectin::platform;

namespace pectin {
struct IOBufferMemoryDescriptor {};
struct IOLock {};
}

static IOBufferMemoryDescriptor backing;
enum class Fault { none, allocation, preparation, missing, fragmented, mapping };
static Fault fault;
static unsigned releases, completions, allocations, locks;
static uint64_t ticks;

extern "C" {
void kpi_clock_get_uptime(uint64_t *value) { *value = ticks; }
void kpi_absolutetime_to_nanoseconds(uint64_t t, uint64_t *n) { *n = 1000 * t; }
void kpi_IODelay(unsigned us) { ticks += us; }
void kpi_IOLockLock(IOLock *) { assert(!locks); ++locks; }
void kpi_IOLockUnlock(IOLock *) { assert(locks == 1); --locks; }
IOBufferMemoryDescriptor *kpi_IOBufferMemoryDescriptor_withOptions(IOOptionBits flags, size_t n, size_t align) {
    ++allocations;
    assert(flags == 0x413 && n == 8192 && align == 16384);   // contiguous, write-combined
    return fault == Fault::allocation ? nullptr : &backing;
}
IOReturn kpi_IOGeneralMemoryDescriptor_prepare(IOMemoryDescriptor *, IODirection dir) {
    assert(dir == kIODirectionInOut);
    return fault == Fault::preparation ? kIOReturnError : kIOReturnSuccess;
}
IOReturn kpi_IOGeneralMemoryDescriptor_complete(IOMemoryDescriptor *, IODirection) {
    ++completions;
    return kIOReturnSuccess;
}
addr64_t kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(IOMemoryDescriptor *, IOByteCount offset,
                                                         IOByteCount *length, IOOptionBits options) {
    assert(offset == 0 && options == 0);
    *length = fault == Fault::fragmented ? 8191 : 8192;
    return fault == Fault::missing ? 0 : 0x8000;
}
alignas(16) static uint8_t mapped[8192];
void *kpi_IOBufferMemoryDescriptor_getBytesNoCopy(IOBufferMemoryDescriptor *) {
    return fault == Fault::mapping ? nullptr : mapped;
}
void kpi_OSObject_release(const OSObject *ptr) {
    assert(ptr == reinterpret_cast<OSObject *>(&backing));
    ++releases;
}
}

static void verify_buffers() {
    UncachedDmaRegion region{};
    assert(!region.alloc(0) && !region.alloc(36 * 1024 * 1024 + 1) && !allocations);
    const Fault cases[] = {Fault::allocation, Fault::preparation, Fault::missing,
                           Fault::fragmented, Fault::mapping, Fault::none};
    for (auto attempt : cases) {
        fault = attempt;
        releases = completions = 0;
        assert(region.alloc(4097, 16384) == (fault == Fault::none));
        if (region.valid()) {
            assert(region.phys == 0x8000 && region.size_bytes == 8192 &&
                   region.uncached_va == reinterpret_cast<uintptr_t>(mapped));
            assert(!releases && !completions);
        } else assert(fault != Fault::none);
        region.release();
        region.release();
        assert(!region.valid() && !region.size_bytes && !region.phys && !region.uncached_va);
        assert(releases == (fault != Fault::allocation));
        assert(completions == (fault != Fault::allocation && fault != Fault::preparation));
    }
}

int main() {
    static_assert(!is_bcm2712_d0(0xd04170) && is_bcm2712_d0(0xd04171));
    static_assert(is_bcm2712_d0(0x180) && is_bcm2712_d0(0x1a0));
    assert(phys_to_bcm2712_dma(0) == 1ULL << 36);
    assert(phys_to_rp1_dma(0xfffffffff) == 0x1fffffffff);
    {
        // max-link-speed is one big-endian cell. Out-of-range values keep Gen 2.
        constexpr uint8_t gen[][4] = {{0, 0, 0, 1}, {0, 0, 0, 3}, {0, 0, 0, 0}, {0, 0, 0, 4}, {1, 0, 0, 3}};
        assert(pcie::link_speed_limit(gen[0], 4) == 1 && pcie::link_speed_limit(gen[1], 4) == 3);
        assert(pcie::link_speed_limit(gen[2], 4) == 2 && pcie::link_speed_limit(gen[3], 4) == 2);
        assert(pcie::link_speed_limit(gen[4], 4) == 2 && pcie::link_speed_limit(gen[1], 8) == 2);
        assert(pcie::link_speed_limit(nullptr, 0) == 2);
    }
    verify_buffers();
    IOLock lock;
    { ScopedIoLock guard(&lock); ScopedIoLock empty(nullptr); assert(locks == 1); }
    assert(!locks);
    uint64_t n = 7;
    assert(!checked_add_u64(UINT64_MAX, 1, n) && n == 7);
    assert(!checked_mul_u64(UINT64_MAX, 2, n) && n == 7);
    assert(checked_mul_u64(UINT64_MAX, 0, n) && !n);
    assert(checked_add_u64(UINT64_MAX - 1, 1, n) && n == UINT64_MAX);
    assert(wait_us_until(0, 0, []{ return true; }));
    assert(!wait_us_until(20, 5, []{ return false; }) && ticks == 20);
    assert(wait_us_until(10, 5, []{ return ticks == 30; }));
    puts("PASS BCM2712 link speed, DMA lifetime, locks, overflow and timeouts");
}
