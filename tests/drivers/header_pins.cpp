// Keep the live RP1 Bank and Claims register operations under the native adapter.
#include "../../crates/driver-gpio/native/requests.hpp"
#include <cassert>
#include <cstdio>

using namespace pectin::header;

struct Registers {
    uint32_t data[128]{};
    unsigned rd32(unsigned r) const { return data[r/4]; }
    void wr32(unsigned r,unsigned v) {
        if (r >= 0x3000) data[(r-0x3000)/4] &= ~v;
        else if (r >= 0x2000) data[(r-0x2000)/4] |= v;
        else data[r/4]=v & ~(1u<<28);
    }
};

int main() {
    Bank<Registers> pins{};
    Claims claims{};
    int owner, other;
    pins.control.wr32(17*8+4,31);
    pins.pads.wr32(72,0x56);
    pins.rio.wr32(0,1<<10);
    claims.reserved=bit(14);
    assert(!claims.claim(pins,14,&owner,0,true,true));
    assert(!claims.claim(pins,28,&owner,0,true,true));
    assert(!claims.claim(pins,4,&owner,0,true,true)); // alternate function
    assert(claims.claim(pins,17,&owner,0,true,true));
    assert(pins.rio.rd32(0)==(bit(17)|bit(10)) && pins.rio.rd32(4)==bit(17));
    assert(!claims.claim(pins,17,&other,0,false,false));
    claims.release(pins,17,&other);
    assert(claims.used==bit(17));
    claims.release(pins,17,&owner);
    assert(!claims.used && pins.rio.rd32(0)==bit(10) && !pins.rio.rd32(4));
    assert(pins.pads.rd32(72)==0x56 && pins.control.rd32(17*8+4)==31);
    assert(claims.claim(pins,17,&owner,1,false,false));
    pins.control.wr32(17*8,3u<<20);
    assert(pins.edges(17)==3 && (pins.pads.rd32(72)&12)==8);
    puts("PASS RP1 pin ownership, register restoration and edges");
}
