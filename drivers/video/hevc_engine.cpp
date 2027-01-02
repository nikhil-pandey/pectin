#include "hevc_engine.hpp"
#include "../../crates/driver-hevc/native/bus.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"
#include "../../crates/driver-hevc/native/engine.hpp"
extern "C" uint32_t pectin_boot_hevc_identity;

// Start-up, ownership, IOMMU2 and interrupt rules were tested on the
// Pi 5 C0. There is no reset sequence. The first thing that does
// not match stops all register access for this boot.
namespace pectin::hevc::engine {
namespace {
using namespace pectin;
using hw::bus::Reg;
using hw::bus::pectin_hevc_read;
using hw::bus::pectin_hevc_write;
constexpr uint32_t operating=(1u<<26)|(1u<<19)|(1u<<16)|(1u<<11)|3u;
constexpr uint32_t clear_tlb=4u, clearing=128u, shared_busy=4u;
constexpr uint32_t c0_disabled=0x80000000u, c0_enabled=0x80000001u;
constexpr uint32_t single=1u<<31, cap=0x8000000fu;
constexpr uint32_t debug_c0=0x20804774u, misc_c0=0x80003ffcu;
constexpr uint64_t ram_end=16ull<<30;
constexpr uint64_t phase_limit=500000000ull;    // ns. A picture needs a few ms

enum : uint32_t { cold, running, dead_state };
uint32_t life=cold, why=0;
bool die(uint32_t line) noexcept {
    uint32_t none=0;
    (void)__atomic_compare_exchange_n(&why,&none,line,false,__ATOMIC_ACQ_REL,__ATOMIC_ACQUIRE);
    __atomic_store_n(&life,dead_state,__ATOMIC_RELEASE);
    klog("[pectin:hevc] decoder stopped until reboot, line %u\n",line);
    if (auto *pe=kpi_IOService_getPlatform()) {
        // Reads only, so that a fault can be explained afterwards.
        kpi_IORegistryEntry_setPropU64(pe,"Pi5HEVCDeadControl",pectin_hevc_read(Reg::control),32u);
        kpi_IORegistryEntry_setPropU64(pe,"Pi5HEVCDeadAddress",pectin_hevc_read(Reg::violation),32u);
        kpi_IORegistryEntry_setPropU64(pe,"Pi5HEVCDead",line,32u);
    }
    return false;
}
#define MUST(x) do { if (!(x)) return die(__LINE__); } while (0)

MmioRegion isp;
volatile uint32_t *apb=nullptr;
uint32_t *root=nullptr, *fault=nullptr;
uint32_t root_page=0, illegal_page=0;
Space *current=nullptr;

// No PiSP job, no peer on the shared translation cache.
bool peaceful() noexcept {
    // The last four bits are the minor revision: 0 on the 8 GB Pi 5, 1 on the Pi 500+.
    if (!isp.valid() || (isp.rd32(0)&~15u)!=0x02252700u) return false;
    for (unsigned i=0;i<2;++i) if (isp.rd32(0x14) || isp.rd32(0x10)) return false;
    return !pectin_hevc_read(Reg::control4) && !pectin_hevc_read(Reg::control5);
}
bool table(uint32_t *&cpu,uint32_t &page) noexcept {
    // One contiguous host page, no mapper, kept for this boot.
    auto *d=kpi_IOBufferMemoryDescriptor_withOptions(0x883u,host_page,host_page);
    if (!d) return false;
    auto *md=reinterpret_cast<IOMemoryDescriptor *>(d);
    if (kpi_IOGeneralMemoryDescriptor_prepare(md,kIODirectionInOut)==kIOReturnSuccess) {
        IOByteCount n=0;
        const uint64_t pa=kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(md,0,&n,0x800u);
        cpu=static_cast<uint32_t *>(kpi_IOBufferMemoryDescriptor_getBytesNoCopy(d));
        if (pa && !(pa%host_page) && n>=host_page && pa<=ram_end-host_page && cpu) {
            mem_zero(cpu,host_page);
            cpu_cache_clean_inv(cpu,host_page);
            page=uint32_t(pa/leaf);
            return true;
        }
        (void)kpi_IOGeneralMemoryDescriptor_complete(md,kIODirectionInOut);
    }
    kpi_OSObject_release(reinterpret_cast<const OSObject *>(d));
    cpu=nullptr;
    return false;
}
bool programmed() noexcept {
    return pectin_hevc_read(Reg::debug)==debug_c0 && pectin_hevc_read(Reg::misc)==(misc_c0&~single) && !pectin_hevc_read(Reg::shoot) &&
        pectin_hevc_read(Reg::root)==root_page && pectin_hevc_read(Reg::illegal)==(single|illegal_page) &&
        pectin_hevc_read(Reg::cap)==cap && !pectin_hevc_read(Reg::start) && !pectin_hevc_read(Reg::end);
}
bool translating() noexcept {
    return pectin_hevc_read(Reg::control)==operating && pectin_hevc_read(Reg::shared)==c0_enabled && programmed();
}
// Requests a flush and waits at most 50 us for it. Done is done: being
// descheduled meanwhile must not look like a fault, so the clock only counts
// while the unit still reports busy.
bool flush(Reg reg,uint32_t value,uint32_t request,uint32_t busy,uint32_t expected) noexcept {
    // The bus issues the write and the extra completion barrier before
    // polling that same register under the existing engine ownership.
    return hw::bus::pectin_hevc_flush(reg,value,request,busy,expected,now_usec);
}
// Shared cache first, then IOMMU2, which this also enables the first time.
bool translate() noexcept {
    return peaceful() && flush(Reg::shared,3u,2u,shared_busy,c0_enabled) && programmed() && peaceful() &&
        flush(Reg::control,operating|clear_tlb,clear_tlb,clearing,operating) && translating();
}
// The firmware is asked at most once a second while jobs run.
uint64_t asked=0;
bool fit() noexcept {
    const auto now=now_usec();
    if (asked && now-asked<1000000u) return true;
    if (!healthy()) return false;
    asked=now;
    return true;
}
bool clean() noexcept {     // no abandoned access was redirected to the fault page
    hw::bus::pectin_hevc_acquire(fault,host_page);
    for (unsigned i=0;i<host_page/4;++i) if (fault[i]) return false;
    return true;
}
void publish_root(const Space *s) noexcept {
    for (uint32_t i=0;i<table_count;++i) root[i]=s && i<s->count ? s->l1[i] : 0u;
    cpu_cache_clean_inv(root,host_page);
    platform::dsb_sy();
}
bool select(Space &s) noexcept {
    if (current==&s) return true;
    s.reachable=true;       // before the first store, and it stays if this fails
    publish_root(&s);
    if (!translate()) return false;
    if (current) current->reachable=false;
    current=&s;
    return true;
}

// ---- interrupt ----
struct Line {
    IOSimpleLock *lock;
    IOService *nub;
    Interrupt irq;
    uint32_t consumed,count,status;
    uint64_t began,ended;
} line;
MmioRegion controller;

// The mailbox owns the APB mapping. Complete each store before starting the
// next register transaction, including the final trigger under the line lock.
void issue(volatile uint32_t *base,hfe_write word) noexcept {
    __asm__ volatile("dsb sy" ::: "memory");
    base[word.reg/4]=word.value;
    __asm__ volatile("dsb sy" ::: "memory");
}
uint32_t read_apb(unsigned offset) noexcept {
    const uint32_t value=apb[offset/4];
    __asm__ volatile("dmb ld" ::: "memory");
    return value;
}
constexpr InterruptBus interrupt_bus{
    []() noexcept { return controller.rd32(0); },
    [](uint32_t value) noexcept { controller.wr32(0,value); },
    []() noexcept {
        line.consumed=read_apb(116);
        line.count=read_apb(112);
        line.status=read_apb(56);
    },
};
bool enable_relay() noexcept {
    register uint64_t x0 __asm__("x0")=0x77770008ull;
    register uint64_t x1 __asm__("x1")=130u;
    register uint64_t x2 __asm__("x2")=1u;
    __asm__ volatile("hvc #0" : "+r"(x0) : "r"(x1),"r"(x2) : "memory");
    return x0==0;
}

struct Guard {
    bool on;
    Guard() noexcept : on(kpi_ml_set_interrupts_enabled(false)) { kpi_IOSimpleLockLock(line.lock); }
    ~Guard() noexcept { kpi_IOSimpleLockUnlock(line.lock); kpi_ml_set_interrupts_enabled(on); }
};
void isr(OSObject *,void *,IOService *nub,int source) noexcept {
    uint64_t now=0;
    kpi_clock_get_uptime(&now);
    kpi_IOSimpleLockLock(line.lock);
    pectin_hevc_irq_acknowledge(&line.irq,&interrupt_bus,!source && nub==line.nub);
    line.ended=now;
    (void)kpi_thread_wakeup_prim(&line.irq.pending,true,kThreadAwakened);
    kpi_IOSimpleLockUnlock(line.lock);
}
bool bind() noexcept {
    auto *entry=kpi_IOBSDRegistryEntryForDeviceTree("/arm-io/hevc");
    if (!entry) return false;
    line.nub=static_cast<IOService *>(kpi_OSMetaClassBase_metaCast(entry,"IOService"));
    line.lock=kpi_IOSimpleLockAlloc();
    if (!line.nub || !line.lock || (!controller.valid() && !controller.map(0x1000840000ull,0x1000)))
        return false;
    if (!pectin_hevc_irq_initialize(&interrupt_bus)) return false;
    // The handler and its state are static and stay registered until reboot.
    return kpi_IOService_registerInterrupt(line.nub,0,reinterpret_cast<OSObject *>(line.nub),isr,nullptr)==kIOReturnSuccess &&
        kpi_IOService_enableInterrupt(line.nub,0)==kIOReturnSuccess && enable_relay();
}
// Writes one phase, starts it and sleeps until its interrupt.
bool phase(const hfe_write *w,unsigned n,uint32_t wanted) noexcept {
    for (unsigned i=0;i<n-1;++i) issue(apb,w[i]);
    uint64_t limit=0,now=0;
    kpi_nanoseconds_to_absolutetime(phase_limit,&limit);
    bool block=false;
    {
        Guard g;
        if (!pectin_hevc_irq_arm(&line.irq,&interrupt_bus,wanted)) return false;
        kpi_clock_get_uptime(&now);
        line.began=now;
        issue(apb,w[n-1]);
    }
    const uint64_t deadline=now+limit;
    {
        Guard g;
        if (!line.irq.pending) block=kpi_assert_wait_deadline(&line.irq.pending,kThreadUnint,deadline)==kThreadWaiting;
    }
    if (block) (void)kpi_thread_block(nullptr);
    Guard g;
    return pectin_hevc_irq_finish(&line.irq,&interrupt_bus,wanted);
}
uint32_t micros(uint64_t from,uint64_t to) noexcept {
    uint64_t ns=0;
    if (to>from) kpi_absolutetime_to_nanoseconds(to-from,&ns);
    return uint32_t(ns/1000u);
}
} // namespace

uint32_t reason() noexcept { return __atomic_load_n(&why,__ATOMIC_ACQUIRE); }
bool usable() noexcept {
    uint32_t on=1;
    (void)kpi_PE_parse_boot_argn("pi5_hevc_irq",&on,sizeof(on));
    return __atomic_load_n(&life,__ATOMIC_ACQUIRE)!=dead_state &&
        __atomic_load_n(&pectin_boot_hevc_identity,__ATOMIC_ACQUIRE)!=0u &&
        on!=0u;
}
bool suitable() noexcept {
    mbox::Telemetry t;
    mbox::pectin_query_telemetry(t);
    return pectin_hevc_telemetry(t.board_rev,t.temp_millic,t.throttled).suitable;
}
bool healthy() noexcept {
    mbox::Telemetry t;
    mbox::pectin_query_telemetry(t);
    return pectin_hevc_telemetry(t.board_rev,t.temp_millic,t.throttled).healthy;
}
bool start() noexcept {
    if (!usable()) return false;
    if (__atomic_load_n(&life,__ATOMIC_ACQUIRE)==running) return true;
    // Up to here a refusal can be repeated later. No decoder access yet.
    if (!healthy()) return false;
    if ((!root && !table(root,root_page)) || (!fault && !table(fault,illegal_page)) ||
        (!isp.valid() && !isp.map(0x1000880000ull,0x18u)) || !hw::bus::pectin_hevc_map(kpi_ml_io_map)) return false;
    // Both clocks are requested once per boot. From here every failure is final.
    uint32_t version=0;
    MUST(mbox::pectin_mailbox_hevc_hold(version,apb));
    MUST(version==0x202u && apb);
    MUST(mbox::pectin_mailbox_hevc_live() && peaceful());
    // The exact disabled C0 state, so nobody else has ever set up IOMMU2.
    MUST(pectin_hevc_read(Reg::debug)==debug_c0 && pectin_hevc_read(Reg::misc)==misc_c0 && !pectin_hevc_read(Reg::control) && !pectin_hevc_read(Reg::shoot));
    MUST(!pectin_hevc_read(Reg::root) && !pectin_hevc_read(Reg::illegal) && !pectin_hevc_read(Reg::start));
    MUST(pectin_hevc_read(Reg::cap)==0xfffu && pectin_hevc_read(Reg::end)==0xfffu && pectin_hevc_read(Reg::shared)==c0_disabled);
    MUST(read_apb(60)==0x202u);
    MUST(bind());
    // Enable translation with an empty root table: nothing is reachable.
    pectin_hevc_write(Reg::misc,misc_c0&~single);
    pectin_hevc_write(Reg::cap,cap);
    pectin_hevc_write(Reg::root,root_page);
    pectin_hevc_write(Reg::start,0);
    pectin_hevc_write(Reg::end,0);
    pectin_hevc_write(Reg::illegal,single|illegal_page);
    platform::dsb_sy();
    MUST(programmed() && !pectin_hevc_read(Reg::control) && pectin_hevc_read(Reg::shared)==c0_disabled);
    MUST(translate());
    __atomic_store_n(&life,running,__ATOMIC_RELEASE);
    klog("[pectin:hevc] service ready\n");
    return true;
}
bool isolate(Space &s) noexcept {
    if (!s.reachable) return true;
    if (__atomic_load_n(&life,__ATOMIC_ACQUIRE)!=running || current!=&s) return false;
    publish_root(nullptr);
    MUST(translate());
    s.reachable=false;
    current=nullptr;
    return true;
}
namespace {
Ran stop(uint32_t line) noexcept { (void)die(line); return Ran::dead; }
}
#undef MUST
#define MUST(x) do { if (!(x)) return stop(__LINE__); } while (0)
Ran run(Space &s,const hfe_write (&one)[HFE_PHASE1_WRITES],const hfe_write (&two)[HFE_PHASE2_WRITES],
        uint32_t commands,Took &t) noexcept {
    t={0,0,0,0};
    if (__atomic_load_n(&life,__ATOMIC_ACQUIRE)!=running) return Ran::dead;
    // Heat, under-voltage or throttling only refuse this job. A lost clock is final.
    if (!mbox::pectin_mailbox_hevc_live() || !fit()) { MUST(mbox::pectin_mailbox_hevc_owned()); return Ran::refused; }
    MUST(peaceful() && translating());
    MUST(select(s));
    MUST(read_apb(60)==0x202u);
    MUST(phase(one,HFE_PHASE1_WRITES,0x45u));
    const uint64_t began=line.began;
    t.entropy=micros(line.began,line.ended);
    t.status=line.status;
    MUST(line.count==commands && line.consumed<=commands);
    MUST(peaceful() && translating() && clean());
    // The vendor driver treats this as a failed picture on a healthy decoder.
    if (line.consumed!=commands) return Ran::stream;
    if (!mbox::pectin_mailbox_hevc_live()) { MUST(mbox::pectin_mailbox_hevc_owned()); return Ran::refused; }
    MUST(phase(two,HFE_PHASE2_WRITES,0x54u));
    t.rebuild=micros(line.began,line.ended);
    t.total=micros(began,line.ended);
    MUST(mbox::pectin_mailbox_hevc_owned() && peaceful() && translating() && clean());
    return Ran::done;
}
#undef MUST
} // namespace pectin::hevc::engine
