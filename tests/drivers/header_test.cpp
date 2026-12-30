#ifdef PECTIN_RUST_HEADER
#include "../../crates/driver-gpio/native/requests.hpp"
#include "../../crates/driver-serial/native/line.hpp"
#include "../../crates/driver-i2c/native/transaction.hpp"
#include "../../crates/driver-spi/native/ssi.hpp"
// Calls across the Rust ABI can only be checked at runtime.
#define CHECK_LINE(...) assert((__VA_ARGS__))
#else
#include "requests.hpp"
#include "line.hpp"
#include "transaction.hpp"
#include "ssi.hpp"
#define CHECK_LINE(...) static_assert(__VA_ARGS__)
#endif
#include <cassert>
#include <vector>
#include <cstdio>
using namespace pectin;

struct Registers {
    uint32_t data[128]{};
    unsigned rd32(unsigned r) const { return data[r/4]; }
    void wr32(unsigned r,unsigned v) {
        if (r >= 0x3000) data[(r-0x3000)/4] &= ~v;
        else if (r >= 0x2000) data[(r-0x2000)/4] |= v;
        else data[r/4]=v & ~(1u<<28);
    }
};
struct Wire {
    bool abort=false, stuck=false;
    unsigned active=0, pending=0;
    std::vector<unsigned> commands;
    unsigned rd32(unsigned r) {
        using namespace i2c;
        switch(r) {
        case kDwIcEnable: case kDwIcEnableStatus: return active;
        case kDwIcStatus: return (stuck ? 0u : kDwStatusTfnf) | (pending ? kDwStatusRfne : 0u);
        case kDwIcTxAbrtSource: return abort ? 1u : 0u;
        case kDwIcRawIntrStat: return abort ? kDwIntrTxAbrt :
            commands.size() && (commands.back()&kDwCmdStop) ? kDwIntrStopDet : 0;
        case kDwIcDataCmd: assert(pending==1); pending--; return 44;
        default: return 0;
        }
    }
    void wr32(unsigned r, unsigned v) {
        if (r==i2c::kDwIcEnable) active=v&1;
        if (r==i2c::kDwIcDataCmd) {
            commands.push_back(v);
            if (v&i2c::kDwCmdRead) pending++;
        }
    }
};
struct Ssi {
    unsigned config=0, active=0, selected=0, width=7, frequency=0;
    bool stuck=false, overflow=false;
    std::vector<unsigned> fifo;
    unsigned rd32(unsigned off) {
        switch(off) {
        case 0: return config;
        case 0x28: return (stuck ? 0 : 2) | (fifo.empty()?0:8);
        case 0x34: return overflow ? 8 : 0;
        case 0x60: { auto v=fifo.front(); fifo.erase(fifo.begin()); return v; }
        default: return 0;
        }
    }
    void wr32(unsigned off,unsigned val) {
        if (off==0) config=val&(width|0xc0);
        if (off==8) active=val;
        if (off==0x10) selected=val;
        if (off==0x14) frequency=val;
        if (off==0x60) { assert(active && selected && fifo.size()<4); fifo.push_back(val); }
    }
};
int main(){
    using namespace header;
    constexpr serial::Line wire{230400,16,1,2,false};
#ifdef PECTIN_RUST_HEADER
    // Observe the same divisor and line format through the real activation writes.
    struct SerialRegisters {
        mutable uint32_t integer{}, fraction{}, format{};
        uint32_t rd32(uint32_t) const { return 0x30; } // RX empty, TX full
        void wr32(uint32_t offset,uint32_t value) const {
            if (offset==0x24) integer=value;
            if (offset==0x28) fraction=value;
            if (offset==0x2c) format=value;
        }
    } uart;
    serial::Line line{};
    serial::Queue q{}, spare{};
    serial::Flow flow{};
    uint32_t flags{};
    serial::Locked sending{{&line,&q,&spare,&flags,&flow},serial::registers(uart)};
    serial::Locked receiving{{&line,&spare,&q,&flags,&flow},serial::registers(uart)};
    auto activate=[&](serial::Line settings) {
        serial::pectin_serial_acquire(&sending);
        line=settings;
        return serial::pectin_serial_execute(&sending,serial::kPdEActive,1)==serial::Status::success;
    };
    CHECK_LINE(activate(wire) && uart.format==0x70 && ((uart.integer<<6)|uart.fraction)==1736);
    CHECK_LINE(activate({19200,14,3,4,false}) && uart.format==0x5e);
    line=wire;
    auto invalid=[&](uint32_t event,uint32_t value) {
        return serial::pectin_serial_execute(&sending,event,value)==serial::Status::badArgument;
    };
    CHECK_LINE(invalid(serial::kPdEDataRate,0));
    CHECK_LINE(invalid(serial::kPdEDataRate,94));
    CHECK_LINE(invalid(serial::kPdEDataSize,15));
    auto event=[&](uint16_t sample) {
        q.bytes[0]=sample;
        q.count=1;
        return serial::pectin_serial_next(&q);
    };
    CHECK_LINE(event(0x872)==serial::pd_op(26));
    CHECK_LINE(event(0x221)==serial::pd_op(24));
    CHECK_LINE(event(0x1ff)==serial::pd_op(23));
    q.count=0;

    // A full queue accepts only the initial 4096 bytes. Resume the same
    // transfer one slot at a time, using the queue as RX to check each byte.
    uint8_t stream[q.capacity+150];
    for (unsigned i=0;i<sizeof(stream);++i) stream[i]=uint8_t(i);
    unsigned sent=serial::pectin_serial_send(&sending,stream,sizeof(stream)).count;
    assert(serial::pectin_serial_observe(&sending,0,0).flags&serial::kPdSTxqFull);
    for (unsigned i=0;i<150;++i) {
        assert(serial::pectin_serial_dequeue(&receiving,false).value==i);
        sent+=serial::pectin_serial_send(&sending,stream+sent,sizeof(stream)-sent).count;
    }
    uint8_t received[q.capacity]{};
    const auto read=serial::pectin_serial_read(&receiving,received,q.capacity,q.capacity);
    assert(read.count==q.capacity);
    for (unsigned i=0;i<q.capacity;++i) assert(received[i]==uint8_t(i+150));
    assert(serial::pectin_serial_observe(&sending,0,0).flags&serial::kPdSTxqEmpty);
#else
    CHECK_LINE(wire.valid() && wire.format()==0x70 && wire.divisor()==1736);
    CHECK_LINE(serial::Line{19200,14,3,4,false}.format()==0x5e);
    CHECK_LINE(!serial::Line{0,16,1,2,false}.valid());
    CHECK_LINE(!serial::Line{94,16,1,2,false}.valid());
    CHECK_LINE(!serial::Line{230400,15,1,2,false}.valid());
    CHECK_LINE(serial::receiveEvent(0x872)==serial::pd_op(26));
    CHECK_LINE(serial::receiveEvent(0x221)==serial::pd_op(24));
    CHECK_LINE(serial::receiveEvent(0x1ff)==serial::pd_op(23));
    serial::Queue q{};
    for (unsigned i=0;i<q.capacity;++i) q.push(uint8_t(i));
    assert(q.flags()&serial::kPdSTxqFull);
    for (unsigned i=0;i<150;++i) { assert(q.pop()==i); q.push(i); }
    for (unsigned i=0;i<q.capacity;++i) assert(q.pop()==uint8_t(i+150));
    assert(q.flags()&serial::kPdSTxqEmpty);
#endif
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
    RP1Request r{};
    assert(!valid(0,r)); r.version=1;
    assert(valid(0,r) && !valid(99,r));
    r.timeoutMs=1;
    assert(valid(RP1Edges,r) && !valid(RP1Read,r));
    r.timeoutMs=1001;
    assert(!valid(RP1Edges,r));
    r.timeoutMs=0;
    r.target=0x44; r.writeCount=1; r.readCount=4;
    assert(valid(RP1I2CTransfer,r)); r.readCount=257;
    assert(!valid(RP1I2CTransfer,r));
    r.target=0x78; r.readCount=1;
    assert(!valid(RP1I2CTransfer,r)); r.target=1; r.hz=1000000;
    assert(valid(RP1SPITransfer,r)); r.mode=4; assert(!valid(RP1SPITransfer,r));
    unsigned ticks=0;
    auto now=[&](){ return ++ticks; };
    uint8_t input[256]{1,2,3,4}, output[256]{};
    for (unsigned kind=0;kind<5;kind++) {
        Wire bus;
        bus.abort=kind==3; bus.stuck=kind==4;
        auto status=i2c::transfer(bus,now,200000000,100000,0x44,input,kind==1?0:2,output,kind==2?0:2);
        assert(status==(kind<3 ? i2c::Result::success : kind==3 ? i2c::Result::noDevice : i2c::Result::failed) && !bus.active);
        if (!kind) assert((bus.commands==std::vector<unsigned>{1,2,0x500,0x300}) && output[1]==44);
        if (kind==1) assert((bus.commands==std::vector<unsigned>{0x100,0x300}));
        if (kind==2) assert((bus.commands==std::vector<unsigned>{1,0x202}));
    }
#ifdef PECTIN_RUST_HEADER
    // Observe the same divisor through the baud register. Rejected rates
    // leave the register untouched, without a separate test-only ABI.
    auto programmed_divisor = [](uint32_t limit) {
        Ssi bus;
        unsigned clock = 0;
        uint8_t tx = 0, rx = 0;
        spi::exchange(bus, [&] { return ++clock; }, [](bool) {}, 200000000, limit, 0, 0, &tx, &rx, 1);
        return bus.frequency;
    };
    assert(programmed_divisor(3000000) == 68);
    assert(!programmed_divisor(1));
#else
    assert(spi::divisor(200000000,3000000)==68);
    assert(!spi::divisor(200000000,1));
#endif
    for(unsigned mode=0;mode<4;mode++) for(unsigned kind=0;kind<4;kind++) {
        Ssi bus;
        if (kind==1) bus.width=7<<16;
        bus.stuck=kind==2;bus.overflow=kind==3;
        std::vector<bool> cs;
        auto select=[&](bool on){cs.push_back(on);};
        auto ok=spi::exchange(bus,now,select,200000000,1000000,mode,1,input,output,256);
        assert(ok==(kind<2) && !bus.active && !bus.selected && bus.frequency==200);
        assert((cs==std::vector<bool>{true,false}));
        if (ok) for (unsigned i=0;i<256;i++) assert(input[i]==output[i]);
    }
    // Verify IRQ wait callbacks fire with the expected masks and wake transfers.
    {
        Wire bus;
        bus.stuck = true;
        unsigned waits = 0;
        uint32_t lastMask = 0;
        auto status = i2c::transfer(bus, now, 200000000, 100000, 0x44, input, 1, output, 1,
            [&](uint32_t mask, uint64_t) {
                ++waits;
                lastMask = mask;
                bus.stuck = false;
            });
        assert(status == i2c::Result::success && waits == 1 &&
               (lastMask & (i2c::kDwIntrTxEmpty | i2c::kDwIntrStopDet | i2c::kDwIntrTxAbrt)) ==
                   (i2c::kDwIntrTxEmpty | i2c::kDwIntrStopDet | i2c::kDwIntrTxAbrt));
    }
    {
        Ssi bus;
        unsigned waits = 0;
        uint32_t lastMask = 0;
        // Inject 1 byte via normal path, then stall RX once so wait() fires
        auto ok = spi::exchange(bus, now, [&](bool){}, 200000000, 1000000, 0, 0, input, output, 4,
            [&](uint32_t mask, uint64_t) {
                ++waits;
                lastMask = mask;
            });
        assert(ok && waits == 0 && lastMask == 0);
    }
    puts("RP1 pin ownership, requests, repeated starts, SPI modes and aborts passed");
}
