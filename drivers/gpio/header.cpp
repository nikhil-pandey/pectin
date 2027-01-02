#include "header.hpp"
#include "controller.hpp"
#include "../../crates/driver-gpio/native/requests.hpp"
#include "edges.hpp"
#include "boot_device.hpp"
#include "rp1.hpp"
#include "platform.hpp"
#include "uart_log.hpp"

namespace pectin::header {
extern "C" void kpi_IOService_detach(IOService *, IOService *);
extern "C" uint32_t kpi_OSMetaClass_getClassSize(const OSMetaClass *);
extern "C" void pectin_gpio_i2c_irq(OSObject *, void *, IOService *, int) noexcept;
extern "C" void pectin_gpio_spi_irq(OSObject *, void *, IOService *, int) noexcept;
extern "C" IOReturn pectin_gpio_i2c(const Bus *, uint32_t enabled, uint32_t clock, uint32_t rate,
                                    const RP1Request *, RP1Reply *) noexcept;
extern "C" IOReturn pectin_gpio_spi(const Bus *, uint32_t enabled, const IoMapping *rio,
                                    uint32_t clock, uint32_t maximum, const RP1Request *, RP1Reply *) noexcept;
Controller *board;

bool Interrupts::prepare(uint64_t base) {
    if (!rp1::msi::prepare(base)) return false;
    auto *entry = kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/rp1-msi");
    if (!entry) return false;
    nub = static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry, "IOService"));
    if (!nub) kpi_OSObject_release(reinterpret_cast<OSObject *>(entry));
    return nub != nullptr;
}

void prepare() noexcept { uartlog::init(); }
namespace {
struct Connection { Interface port; bool closed, localUser; };
Connection &connection(void *client) {
    auto *end=static_cast<uint8_t *>(client)+board->clientBytes;
    return *reinterpret_cast<Connection *>(end-sizeof(Connection));
}

Inventory inventory(const Controller &b, Interface port) {
    const auto &c = b.config;
    return pectin_gpio_inventory(port, b.claims.reserved, b.claims.used, b.irq.enabled,
                                 c.i2cHz, c.spiHz[0], c.spiHz[1]);
}

IOReturn dispatch(void *client, unsigned op, const RP1Request &r, RP1Reply &out) {
    auto &b=*board;
    auto &c=b.config;
    auto &pins=b.bank;
    auto &claims=b.claims;
    const unsigned n=r.target;
    if (connection(client).closed) return kIOReturnNotOpen;
    out.version=RP1Version;
    if (op==RP1Inventory) {
        const auto info = inventory(b, connection(client).port);
        out.reserved = info.reserved;
        out.claimed = info.claimed;
        out.interrupts = info.interrupts;
        out.i2cHz = info.i2cHz;
        out.spiMask = info.spiMask;
        return kIOReturnSuccess;
    }
    if (op==RP1I2CTransfer) {
        if (!c.i2cHz) return kIOReturnOffline;
        return pectin_gpio_i2c(&b.wire, b.irq.enabled, c.busClock, c.i2cHz, &r, &out);
    }
    if (op==RP1SPITransfer) {
        if (!c.spiHz[n]) return kIOReturnOffline;
        for (auto *d=c.targets;d;d=d->next)
            if (d->spi && d->address==n && d->mode!=r.mode) return kIOReturnBadArgument;
        return pectin_gpio_spi(&b.ssi, b.irq.enabled, &pins.rio.mapping(), c.busClock, c.spiHz[n], &r, &out);
    }
    if (op==RP1Claim) {
        auto io=pins.registers();
        return pectin_gpio_claim(&claims,&io,n,client,r.bias,r.direction,r.level) ?
               kIOReturnSuccess : kIOReturnExclusiveAccess;
    }
    if (claims.owner[n]!=client) return kIOReturnNotOpen;
    switch (op) {
        case RP1Read: out.level=pins.read(n); break;
        case RP1Write:
            if (!(claims.outputs & bit(n))) return kIOReturnBadArgument;
            pins.set(n,r.level);
            break;
        case RP1Release: releasePin(n,client); break;
        case RP1Watch:
            if (!(b.irq.enabled&1)) return kIOReturnOffline;
            if (claims.outputs & bit(n)) return kIOReturnBadArgument;
            watch(n,r.level);
            break;
        default: return kIOReturnUnsupported;
    }
    return kIOReturnSuccess;
}

// Register the wait under the same lock as the ISR. Release both locks
// before blocking, then recheck ownership in case the connection closed.
IOReturn collect(void *client,const RP1Request &r,RP1Reply &out) {
    auto &b=*board;
    const auto n=r.target;
    uint64_t deadline,delta;
    kpi_clock_get_uptime(&deadline);
    kpi_nanoseconds_to_absolutetime(uint64_t(r.timeoutMs)*1000000,&delta);
    deadline+=delta;
    bool wait=r.timeoutMs!=0;
    for (;;) {
        int result;
        {
            platform::ScopedIoLock guard(b.lock);
            if (connection(client).closed || b.claims.owner[n]!=client) return kIOReturnNotOpen;
            if (!(b.watched&bit(n))) return kIOReturnNotReady;
            EdgeGuard events;
            auto &record=b.events[n];
            const auto [edges, ready] = pectin_gpio_collect_edges(record, wait);
            if (ready) {
                out.version=RP1Version;
                out.rising=record.rising;
                out.falling=record.falling;
                out.edges=edges;
                record={};
                return kIOReturnSuccess;
            }
            result=kpi_assert_wait_deadline(&record,2,deadline);
        }
        if (result==kThreadWaiting) result=kpi_thread_block(nullptr);
        if (result==kThreadTimedOut) wait=false;
        else if (result!=kThreadAwakened) return kIOReturnAborted;
    }
}

IOReturn invoke(void *client, uint32_t op, IOExternalMethodArguments *args,
                IOExternalMethodDispatch *, OSObject *, void *) {
    if (!args || args->scalarInputCount || args->scalarOutputCount || args->asyncWakePort ||
        args->structureInputDescriptor || args->structureOutputDescriptor ||
        !args->structureInput || !args->structureOutput ||
        args->structureInputSize!=sizeof(RP1Request) || args->structureOutputSize!=sizeof(RP1Reply))
        return kIOReturnBadArgument;
    if (!accepts(connection(client).port,op)) return kIOReturnUnsupported;
    if (!permits(op,connection(client).localUser,kpi_kauth_getuid())) return kIOReturnNotPrivileged;
    RP1Request request;
    mem_copy(&request,args->structureInput,sizeof(request));
    if (!valid(op,request)) return kIOReturnBadArgument;
    RP1Reply out;
    mem_zero(&out,sizeof(out));
    IOReturn result;
    if (op==RP1Edges) result=collect(client,request,out);
    else {
        platform::ScopedIoLock guard(board->lock);
        result=dispatch(client,op,request,out);
    }
    if (!result) mem_copy(args->structureOutput,&out,sizeof(out));
    else args->structureOutputSize=0;
    return result;
}

void reclaim(void *client) {
    platform::ScopedIoLock guard(board->lock);
    if (connection(client).closed) return;
    connection(client).closed=true;
    if (connection(client).port==Interface::gpio)
        for (unsigned i=0;i<pinCount;++i) releasePin(i,client);
}
IOReturn close(void *client) {
    reclaim(client);
    kpi_IOService_terminate(static_cast<IOService *>(client),0);
    return kIOReturnSuccess;
}
void destroy(void *client) {
    reclaim(client);
    auto base=reinterpret_cast<void (*)(void *)>(kpi_vtable_IOUserClient[2+kpi::kSlotDtorD1]);
    base(client);
    kpi_IOFreeData(client,board->clientBytes);
}
IOReturn open(void *self, task_t task, void *security, uint32_t type, OSDictionary *props,
              IOUserClient **handler) {
    if (!handler) return kIOReturnBadArgument;
    *handler=nullptr;
    auto &b=*board;
    if (type || !self) return kIOReturnUnsupported;
    auto *provider=static_cast<IOService *>(self);
    Interface port;
    if (provider==b.gpio.node) port=Interface::gpio;
    else if (provider==b.i2c.node) port=Interface::i2c;
    else if (provider==b.spi.node) port=Interface::spi;
    else return kIOReturnUnsupported;
    auto *client=static_cast<IOService *>(kpi_IOMallocData(b.clientBytes));
    if (!client) return kIOReturnNoMemory;
    mem_zero(client,b.clientBytes);
    kpi_IOUserClient_ctor(client,b.clientClass.as_meta());
    connection(client).port=port;
    connection(client).localUser=!kpi_IOUserClient_clientHasPrivilege(security,"local"); // kIOClientPrivilegeLocalUser
    install_vptr(client,b.clientMethods);
    kpi_OSMetaClass_instanceConstructed(b.clientClass.as_meta());
    if (kpi_IOUserClient_initWithTask4(client,task,security,type,props) && kpi_IOService_attach(client,provider)) {
        if (kpi_IOService_start(client,provider)) {
            *handler=reinterpret_cast<IOUserClient *>(client);
            return kIOReturnSuccess;
        }
        kpi_IOService_detach(client,provider);
    }
    kpi_OSObject_release(reinterpret_cast<OSObject *>(client));
    return kIOReturnError;
}
IOReturn basic(void *self, task_t task, void *security, uint32_t type, IOUserClient **handler) {
    return open(self,task,security,type,nullptr,handler);
}
OSObject *noFactory(const OSMetaClass *) { return nullptr; }
const OSMetaClass *meta(void *self) {
    auto &b=*board;
    if (self==b.gpio.node) return b.gpio.type.as_meta();
    if (self==b.i2c.node) return b.i2c.type.as_meta();
    return b.spi.type.as_meta();
}
const OSMetaClass *clientMeta(void *) { return board->clientClass.as_meta(); }

bool prepareClients(Controller &b) {
    const auto base=kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOUserClient);
    if (!base || base>8192) return false;
    b.clientBytes=base+16;
    static_assert(sizeof(Connection)<=16);
    auto *mod=kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    if (!mod) return false;
    const bool ready=b.clientClass.init("PectinRP1IOClient",&kpi_gMetaClass_IOUserClient,b.clientBytes,noFactory);
    if (kpi_OSMetaClass_postModLoad(mod) || !ready) return false;
    b.clientMethods=clone_vtable(kpi_vtable_IOUserClient,kpi::kVtableSlotsIOUserClient);
    if (!b.clientMethods) return false;
    set_vslot(b.clientMethods,kpi::kSlotDtorD0,destroy);
    set_vslot(b.clientMethods,kpi::kSlotGetMetaClass,clientMeta);
    set_vslot(b.clientMethods,kpi::kSlotUCClientClose,close);
    set_vslot(b.clientMethods,kpi::kSlotUCExternalMethod,invoke);
    return true;
}

IOService *create(Service &s,const char *type,const char *name,const char *compatible,
                  unsigned offset,unsigned pins) {
    auto *parent=rp1::provider();
    const auto bytes=kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOService);
    if (!parent || !bytes || bytes>8192) return nullptr;
    auto *mod=kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    if (!mod) return nullptr;
    const bool ready=s.type.init(type,&kpi_gMetaClass_IOService,bytes,noFactory);
    if (kpi_OSMetaClass_postModLoad(mod) || !ready) return nullptr;
    auto *methods=clone_vtable(kpi_vtable_IOService,kpi::kVtableSlotsIOService);
    if (!methods) return nullptr;
    set_vslot(methods,kpi::kSlotGetMetaClass,meta);
    set_vslot(methods,kpi::kSlotNewUserClient5,open);
    set_vslot(methods,kpi::kSlotNewUserClient4,basic);
    s.node=static_cast<IOService *>(kpi_IOMallocData(bytes));
    auto *svc=s.node;
    if (!svc) return nullptr;
    mem_zero(svc,bytes);
    kpi_IOService_ctor(svc,s.type.as_meta());
    install_vptr(svc,methods);
    kpi_OSMetaClass_instanceConstructed(s.type.as_meta());
    if (!kpi_IOService_init(svc,nullptr)) return s.node=nullptr;
    kpi_IORegistryEntry_setName(svc,name,nullptr);
    kpi_IORegistryEntry_setPropStr(svc,"IOClass",type);
    kpi_IORegistryEntry_setPropStr(svc,"IOUserClientClass","PectinRP1IOClient");
    kpi_IORegistryEntry_setPropStr(svc,"compatible",compatible);
    kpi_IORegistryEntry_setPropU64(svc,"RP1RegisterOffset",offset,32);
    kpi_IORegistryEntry_setPropU64(svc,"GPIOPinMask",pins,32);
    if (!kpi_IOService_attach(svc,parent)) return s.node=nullptr;
    if (!kpi_IOService_start(svc,parent)) {
        kpi_IOService_detach(svc,parent);
        return s.node=nullptr;
    }
    return svc;
}

const OSMetaClass *peripheralMeta(void *) { return board->peripheralClass.as_meta(); }

// Only the firmware can identify a target on these buses. Publish matching
// properties without sending any traffic, even to an address that would ACK.
void publishTargets(Controller &b) {
    if (!b.config.targets) return;
    const auto bytes=kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOService);
    if (!bytes || bytes>8192) return;
    auto *mod=kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    if (!mod) return;
    constexpr auto type="PectinRP1Peripheral";
    const bool ready=b.peripheralClass.init(type,&kpi_gMetaClass_IOService,bytes,noFactory);
    if (kpi_OSMetaClass_postModLoad(mod) || !ready) return;
    auto *methods=clone_vtable(kpi_vtable_IOService,kpi::kVtableSlotsIOService);
    if (!methods) return;
    set_vslot(methods,kpi::kSlotGetMetaClass,peripheralMeta);
    for (auto *d=b.config.targets;d;d=d->next) {
        auto *parent=d->spi ? b.spi.node : b.i2c.node;
        if (!parent || !d->compatible[0] || (d->spi && !b.config.spiHz[d->address])) continue;
        auto *svc=static_cast<IOService *>(kpi_IOMallocData(bytes));
        if (!svc) return;
        mem_zero(svc,bytes);
        kpi_IOService_ctor(svc,b.peripheralClass.as_meta());
        install_vptr(svc,methods);
        kpi_OSMetaClass_instanceConstructed(b.peripheralClass.as_meta());
        if (!kpi_IOService_init(svc,nullptr)) continue;
        kpi_IORegistryEntry_setName(svc,d->compatible,nullptr);
        kpi_IORegistryEntry_setPropStr(svc,"IOClass",type);
        kpi_IORegistryEntry_setPropStr(svc,"compatible",d->compatible);
        kpi_IORegistryEntry_setPropU64(svc,d->spi ? "ChipSelect" : "I2CAddress",d->address,32);
        if (d->spi) {
            kpi_IORegistryEntry_setPropU64(svc,"MaxClockFrequency",d->hz,32);
            kpi_IORegistryEntry_setPropU64(svc,"SPIMode",d->mode,32);
        }
        if (!kpi_IOService_attach(svc,parent)) continue;
        if (kpi_IOService_start(svc,parent)) kpi_IOService_registerService(svc,0);
        else kpi_IOService_detach(svc,parent);
    }
}

void publishControllers(Controller &b) {
    const auto &c=b.config;
    if (!prepareClients(b)) return;
    const auto spiMask = inventory(b, Interface::spi).spiMask;
    if (auto *s=create(b.gpio,RP1_GPIO_SERVICE,"gpio","raspberrypi,rp1-gpio",0xd0000,
                       ((1u<<pinCount)-1)&~c.reserved)) {
        kpi_IORegistryEntry_setPropU64(s,"ReservedGPIO",c.reserved,32);
        kpi_IORegistryEntry_setPropU64(s,"ConflictGPIO",c.conflict,32);
        kpi_IORegistryEntry_setPropBool(s,"EdgeInterrupts",b.irq.enabled&1);
        kpi_IOService_registerService(s,0);
    }
    if (c.i2cHz) {
        if (auto *s=create(b.i2c,RP1_I2C_SERVICE,"i2c1","snps,designware-i2c",0x74000,i2cPins)) {
            kpi_IORegistryEntry_setPropU64(s,"ClockFrequency",c.i2cHz,32);
            kpi_IOService_registerService(s,0);
        }
    }
    if (spiMask) {
        if (auto *s=create(b.spi,RP1_SPI_SERVICE,"spi0","snps,dw-apb-ssi",0x50000,spiPins)) {
            kpi_IORegistryEntry_setPropU64(s,"ChipSelectMask",spiMask,32);
            kpi_IOService_registerService(s,0);
        }
    }
}
} // namespace

extern "C" void pectin_header_serial(uint8_t *uarts, uint8_t flow, IOService *nub, uint32_t *enabled,
                                     const IoMapping *clocks, const IoMapping *control,
                                     const IoMapping *pads, const IoMapping *rio) noexcept;

void start() noexcept {
    const auto &plan=bootdev::ports();
    if (!plan.valid || board) return;
    const auto base=rp1::base();
    if (!base || !rp1::provider()) return;
    board=static_cast<Controller *>(kpi_IOMallocData(sizeof(Controller)));
    if (!board) return;
    auto &b=*board;
    mem_zero(&b,sizeof(b));
    auto &pins=b.bank;
    b.lock=kpi_IOLockAlloc();
    if (!b.lock || !pins.control.map(base+0xd0000,0x4000) || !pins.rio.map(base+0xe0000,0x4000) ||
        !pins.pads.map(base+0xf0000,0x80) || !b.clocks.map(base+0x18000,0x100) ||
        pins.control.rd32(4)==UINT32_MAX) return;
    auto &c=b.config;
    c=plan;
    // A firmware owner may already be driving a pad independently of
    // pinctrl. Never take it away, even if a controller node requests it.
    const auto io=pins.registers();
    for (unsigned i=0;i<pinCount;++i) {
        if (pectin_gpio_available(&io,i)) continue;
        if (i<2 && !(c.uarts&bit(1))) continue;
        if ((i==14 || i==15) && uartlog::g_uart.physical==uartlog::headerPA) continue;
        c.reserve(bit(i));
    }
    c.resolve();
    b.claims.reserved=c.reserved;
    if (c.i2cHz) {
        if (!b.wire.io.map(base+0x74000,0x1000) || b.wire.io.rd32(0xfc)!=0x44570140u) c.i2cHz=0;
        else for (unsigned i=2;i<=3;++i) pins.mux(i,3,RP1PullUp);
    }
    if (c.spiHz[0] || c.spiHz[1]) {
        if (!b.ssi.io.map(base+0x50000,0x130) || b.ssi.io.rd32(8)!=0) c.spiHz[0]=c.spiHz[1]=0;
        else {
            for (unsigned i=0;i<2;++i) if (c.spiHz[i]) pins.mux(8-i,5,RP1PullUp,true,true);
            for (unsigned i=9;i<=11;++i) pins.mux(i,0,RP1NoPull,false,false,true);
        }
    }
    b.edgeLock=kpi_IOSimpleLockAlloc();
    b.wire.lock=b.ssi.lock=b.edgeLock;
    if (c.interruptMap && b.edgeLock && !pins.control.rd32(0x11c) &&
        !pins.control.rd32(0x120) && b.irq.prepare(base)) {
        b.irq.route(0,gpioInterrupt,nullptr);
        if (c.i2cHz) b.irq.route(kI2cVector, pectin_gpio_i2c_irq, &b.wire);
        if (c.spiHz[0] || c.spiHz[1]) b.irq.route(kSpiVector, pectin_gpio_spi_irq, &b.ssi);
        pectin_header_serial(&c.uarts, c.flow, b.irq.nub, &b.irq.enabled, &b.clocks.mapping(),
                             &pins.control.mapping(), &pins.pads.mapping(), &pins.rio.mapping());
    } else c.uarts=0;
    publishControllers(b);
    publishTargets(b);
}
} // namespace pectin::header
