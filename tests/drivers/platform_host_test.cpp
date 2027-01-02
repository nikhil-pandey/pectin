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
static_assert(!UncachedDmaRegion{}.valid());
static_assert(UncachedDmaRegion{&backing, 0x8000, 1, 8192}.valid());
static unsigned locks;
static uint64_t ticks;

extern "C" {
void kpi_clock_get_uptime(uint64_t *value) { *value = ticks; }
void kpi_absolutetime_to_nanoseconds(uint64_t t, uint64_t *n) { *n = 1000 * t; }
void kpi_IODelay(unsigned us) { ticks += us; }
void kpi_IOLockLock(IOLock *) { assert(!locks); ++locks; }
void kpi_IOLockUnlock(IOLock *) { assert(locks == 1); --locks; }
}

int main() {
    static_assert(!is_bcm2712_d0(0xd04170) && is_bcm2712_d0(0xd04171));
    static_assert(is_bcm2712_d0(0x180) && is_bcm2712_d0(0x1a0));
    assert(phys_to_rp1_dma(0xfffffffff) == 0x1fffffffff);
    IOLock lock;
    { ScopedIoLock guard(&lock); ScopedIoLock empty(nullptr); assert(locks == 1); }
    assert(!locks);
    assert(wait_us_until(0, 0, []{ return true; }));
    assert(!wait_us_until(20, 5, []{ return false; }) && ticks == 20);
    assert(wait_us_until(10, 5, []{ return ticks == 30; }));
    puts("PASS BCM2712 link properties, DMA record layout, locks and timeouts");
}
