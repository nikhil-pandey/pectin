#include "vma2_kpi.hpp"
#include <cassert>
#include <cstdio>

using namespace pectin;

alignas(16) static uint8_t registers[2*kHostPageSize];
static bool fail;

extern "C" uintptr_t kpi_ml_io_map(uint64_t address, uint64_t length) {
    assert(address == 0x4000 && length == sizeof registers);
    return fail ? 0 : reinterpret_cast<uintptr_t>(registers);
}

int main() {
    assert(IoPages::covering(0, 16384).length == 16384);
    assert(IoPages::covering(1, 16384).length == 32768);
    assert(IoPages::covering(UINT64_MAX, 2).length == 0);
    assert(IoPages::covering(0, UINT64_MAX).length == 0);
    MmioRegion r;
    assert(!r.valid() && !r.map(0, 0) && r.map(0x7ffc, 8));
    r.wr16(0, 9);
    r.wr16(2, 2);
    r.wr32(4, 0x12345678);
    assert(r.rd32(0) == 0x20009 && r.rd16(6) == 0x1234);
    fail = true;
    assert(!r.map(0x7ffc, 16) && r.raw() == registers + 16380);
    puts("PASS I/O page planning, register widths and mapping failures");
}
