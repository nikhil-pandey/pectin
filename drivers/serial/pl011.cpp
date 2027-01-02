#include "controller.hpp"
#include "rp1.hpp"
#include "../../crates/driver-serial/native/line.hpp"

namespace pectin::header {
namespace {
using namespace serial;
IOReturn serialResult(Status status) {
    switch (status) {
        case Status::success: return kIOReturnSuccess;
        case Status::notOpen: return kIOReturnNotOpen;
        case Status::unsupported: return kIOReturnUnsupported;
        case Status::badArgument: return kIOReturnBadArgument;
        case Status::busy: return kIOReturnBusy;
        case Status::wait: return kIOReturnError; // Native wait loops consume this first.
    }
    return kIOReturnError;
}

struct Port {
    alignas(8) uint8_t base[256]; // IORS232SerialStreamSync, size checked before construction
    MmioRegion io;
    IOSimpleLock *lock;
    Line line;
    Queue tx,rx;
    unsigned vector, flags;
    Flow flow;

    Locked locked() {
        return {{&line,&tx,&rx,&flags,&flow},serial::registers(io)};
    }

    bool active() const { return flags&kPdSActive; }
    void wake() { kpi_thread_wakeup_prim(this,false,kThreadAwakened); }
    void initialStop() {
        // Routing can deliver an IRQ here, before the first guarded acquire.
        // Keep the original inactive reset native and never lend the port
        // or queues to Rust while the guard is absent.
        flags &= kPdSAcquired;
        io.wr32(0x38,0);
        io.wr32(0x30,0);
        io.wr32(0x44,0x7ff);
        io.wr32(0x2c,0);
        tx.first=tx.count=0;
        rx.first=rx.count=0;
        flow.throttled=flow.paused=flow.controlPending=flow.awaitingTx=false;
        wake();
    }
};

// All queue changes (including the ISR) hold the same simple lock. Enroll
// the waiter before unlocking so the last receive interrupt cannot be lost.
struct Guard {
    Port &p;
    bool previous;
    explicit Guard(void *self) : p(*static_cast<Port *>(self)) { take(); }
    void take() { previous=kpi_ml_set_interrupts_enabled(false); kpi_IOSimpleLockLock(p.lock); }
    void drop() { kpi_IOSimpleLockUnlock(p.lock); kpi_ml_set_interrupts_enabled(previous); }
    ~Guard() { drop(); }
    bool wait(uint64_t drain=0) {
        uint64_t deadline=0;
        if (drain) {
            // PL011 interrupts at a FIFO threshold, not when the shifter
            // empties. Only a client waiting for drain needs a timed wake.
            uint64_t delta;
            kpi_clock_get_uptime(&deadline);
            kpi_nanoseconds_to_absolutetime(drain,&delta);
            deadline+=delta;
        }
        constexpr int abortSafe=2, interrupted=2;
        int result=kpi_assert_wait_deadline(&p,abortSafe,deadline);
        drop();
        if (result==kThreadWaiting) result=kpi_thread_block(nullptr);
        take();
        return result!=interrupted;
    }
};

void interrupt(OSObject *,void *arg,IOService *,int) {
    auto &p=*static_cast<Port *>(arg);
    kpi_IOSimpleLockLock(p.lock);
    const auto pending=p.io.rd32(0x40);
    p.io.wr32(0x44,pending);
    if (p.active()) {
        auto view=p.locked();
        pectin_serial_pump(&view,pending&32);
    }
    board->irq.acknowledge(p.vector);
    p.wake();
    kpi_IOSimpleLockUnlock(p.lock);
}
IOReturn acquire(void *self,bool sleep) {
    Guard g(self);
    auto &p=g.p;
    while (p.flags&kPdSAcquired) {
        if (!sleep) return kIOReturnExclusiveAccess;
        if (!g.wait()) return kIOReturnAborted;
    }
    auto view=p.locked();
    pectin_serial_acquire(&view);
    return kIOReturnSuccess;
}
IOReturn release(void *self) {
    Guard g(self);
    auto view=g.p.locked();
    pectin_serial_stop(&view);
    g.p.wake();
    g.p.flags=0;
    return kIOReturnSuccess;
}
uint32_t get(void *self) {
    Guard g(self);
    const auto view=g.p.locked();
    return pectin_serial_observe(&view,0,0).flags;
}
IOReturn set(void *self,unsigned value,unsigned mask) {
    Guard g(self);
    auto view=g.p.locked();
    const auto status=pectin_serial_set(&view,value,mask);
    if (status==Status::success) g.p.wake();
    return serialResult(status);
}
IOReturn watchState(void *self,unsigned *value,unsigned mask) {
    if (!value || !mask) return kIOReturnBadArgument;
    Guard g(self);
    const auto desired=*value;
    for (;;) {
        const auto view=g.p.locked();
        const auto current=pectin_serial_observe(&view,desired,mask);
        *value=current.flags;
        if (current.status!=Status::wait) return serialResult(current.status);
        if (!g.wait(current.drainNs)) return kIOReturnAborted;
    }
}
IOReturn execute(void *self,unsigned event,unsigned value) {
    Guard g(self);
    auto view=g.p.locked();
    const auto status=pectin_serial_execute(&view,event,value);
    if (status==Status::success) g.p.wake();
    return serialResult(status);
}
IOReturn request(void *self,unsigned event,unsigned *v) {
    if (!v) return kIOReturnBadArgument;
    Guard g(self);
    const auto view=g.p.locked();
    const auto result=pectin_serial_request(&view,event);
    if (!result.supported) return kIOReturnUnsupported;
    *v=result.value;
    return kIOReturnSuccess;
}
IOReturn send(void *self,uint8_t *bytes,unsigned size,unsigned *done,bool sleep) {
    if (!done || (size && !bytes)) return kIOReturnBadArgument;
    Guard g(self);
    *done=0;
    while (*done<size) {
        auto view=g.p.locked();
        const auto result=pectin_serial_send(&view,bytes+*done,size-*done);
        if (result.status==Status::wait) {
            if (!sleep) break;
            if (!g.wait()) return kIOReturnAborted;
            continue;
        }
        if (result.status!=Status::success) return serialResult(result.status);
        *done+=result.count;
        g.p.wake();
    }
    return kIOReturnSuccess;
}
IOReturn readBytes(void *self,uint8_t *bytes,unsigned size,unsigned *done,unsigned minimum) {
    if (!done || (size && !bytes) || minimum>size) return kIOReturnBadArgument;
    Guard g(self);
    *done=0;
    for (;;) {
        auto view=g.p.locked();
        const auto result=pectin_serial_read(&view,size ? bytes+*done : nullptr,size-*done,minimum-*done);
        *done+=result.count;
        if (result.status!=Status::wait) return serialResult(result.status);
        if (!g.wait()) return kIOReturnAborted;
    }
}
uint32_t nextEvent(void *self) {
    Guard g(self);
    return pectin_serial_next(&g.p.rx);
}
IOReturn dequeue(void *self,unsigned *event,unsigned *value,bool sleep) {
    if (!event || !value) return kIOReturnBadArgument;
    Guard g(self);
    for (;;) {
        auto view=g.p.locked();
        const auto result=pectin_serial_dequeue(&view,sleep);
        if (result.status==Status::wait) {
            if (!g.wait()) return kIOReturnAborted;
            continue;
        }
        if (result.status!=Status::success) return serialResult(result.status);
        *event=result.code;
        *value=result.value;
        return kIOReturnSuccess;
    }
}
IOReturn enqueue(void *self,unsigned event,unsigned value,bool sleep) {
    const auto delay=pectin_serial_delay(event,value,sleep);
    if (delay.supported) {
        kpi_IOSleep(delay.value);
        return kIOReturnSuccess;
    }
    return execute(self,event,value);
}

const OSMetaClass *meta(void *) { return board->serialClass.as_meta(); }
OSObject *noFactory(const OSMetaClass *) { return nullptr; }
void freePort(void *) {} // permanently attached platform device
bool methods() {
    auto &b=*board;
    auto *mod=kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    if (!mod) return false;
    bool ok=b.serialClass.init("PectinRP1Serial",&kpi_gMetaClass_IORS232SerialStreamSync,sizeof(Port),noFactory);
    kpi_OSMetaClass_postModLoad(mod);
    if (!ok) return false;
    auto *m=clone_vtable(kpi_vtable_IORS232SerialStreamSync,kpi::kVtableSlotsIORS232SerialStreamSync);
    if (!m) return false;
    set_vslot(m,kpi::kSlotGetMetaClass,meta);
    set_vslot(m,kpi::kSlotFree,freePort);
    set_vslot(m,kpi::kSlotSerAttach,kpi_IOService_attach);
    set_vslot(m,kpi::kSlotSerAcquirePort,acquire);
    set_vslot(m,kpi::kSlotSerReleasePort,release);
    set_vslot(m,kpi::kSlotSerSetState,set);
    set_vslot(m,kpi::kSlotSerGetState,get);
    set_vslot(m,kpi::kSlotSerWatchState,watchState);
    set_vslot(m,kpi::kSlotSerNextEvent,nextEvent);
    set_vslot(m,kpi::kSlotSerExecuteEvent,execute);
    set_vslot(m,kpi::kSlotSerRequestEvent,request);
    set_vslot(m,kpi::kSlotSerEnqueueEvent,enqueue);
    set_vslot(m,kpi::kSlotSerDequeueEvent,dequeue);
    set_vslot(m,kpi::kSlotSerEnqueueData,send);
    set_vslot(m,kpi::kSlotSerDequeueData,readBytes);
    b.serialMethods=m;
    return true;
}
bool publish(unsigned i) {
    auto &b=*board;
    auto *p=static_cast<Port *>(kpi_IOMallocData(sizeof(Port)));
    if (!p) return false;
    mem_zero(p,sizeof(Port));
    p->lock=kpi_IOSimpleLockAlloc();
    if (!p->lock || !p->io.map(rp1::base()+uartOffset(i),0x100) ||
        (p->io.rd32(0x18)&8) || p->io.rd32(0x38) || p->io.rd32(0x48)) {
        if (p->lock) kpi_IOSimpleLockFree(p->lock);
        kpi_IOFreeData(p,sizeof(Port));
        return false;
    }
    p->flow.wired=b.config.flow&bit(i);
    p->vector=i+1;
    auto *svc=reinterpret_cast<IOService *>(p);
    kpi_IORS232SerialStreamSync_ctor(p,b.serialClass.as_meta());
    install_vptr(p,b.serialMethods);
    kpi_OSMetaClass_instanceConstructed(b.serialClass.as_meta());
    if (!kpi_IOService_init(svc,nullptr)) return false;
    char name[]="uart0";
    name[4]+=i;
    kpi_IORegistryEntry_setName(svc,name,nullptr);
    kpi_IORegistryEntry_setPropStr(svc,"IOTTYBaseName","uart");
    kpi_IORegistryEntry_setPropStr(svc,"IOTTYSuffix",name+4);
    kpi_IORegistryEntry_setPropStr(svc,"compatible","arm,pl011-axi");
    kpi_IORegistryEntry_setPropU64(svc,"RP1RegisterOffset",uartOffset(i),32);
    kpi_IORegistryEntry_setPropU64(svc,"GPIOPinMask",uartPins(i,p->flow.wired),32);
    if (!b.irq.route(p->vector,interrupt,p)) return false;
    p->initialStop();
    auto pin=txPin(i), alt=i ? 2u : 4u;
    b.bank.mux(pin,alt,RP1NoPull);
    b.bank.mux(pin+1,alt,RP1PullUp);
    if (p->flow.wired) {
        b.bank.mux(pin+2,alt,RP1PullUp);
        b.bank.mux(pin+3,alt,RP1NoPull);
    }
    if (!kpi_IOService_attach(svc,rp1::provider())) return false;
    kpi_IOService_registerService(svc,0);
    return true;
}
} // namespace

extern "C" uint32_t kpi_OSMetaClass_getClassSize(const OSMetaClass *);
void publishSerial() {
    auto &b=*board;
    const unsigned enabled=b.config.uarts;
    b.config.uarts=0;
    const auto size=kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IORS232SerialStreamSync);
    if (!enabled || !size || size>sizeof(Port::base) || (b.clocks.rd32(0x54)&0xbe0)!=0x840 ||
        b.clocks.rd32(0x58)!=1 || !methods()) return;
    for (unsigned i=0;i<5;++i) if ((enabled&bit(i)) && publish(i)) b.config.uarts|=bit(i);
}
} // namespace pectin::header
