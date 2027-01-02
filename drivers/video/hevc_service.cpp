#include "hevc_service.hpp"
#include "hevc_engine.hpp"
#include "../../crates/driver-hevc/native/bus.hpp"
#include "v3d71_hw.hpp"
#include "hevc_uapi.h"
#include "../../crates/driver-hevc/native/service.hpp"

// Clang lowers large initializers and copies to these. Keep them inside.
extern "C" __attribute__((visibility("hidden"),noinline)) void *memset(void *dst,int value,size_t n) noexcept {
    volatile auto *b=static_cast<volatile uint8_t *>(dst);
    for (size_t i=0;i<n;++i) b[i]=uint8_t(value);
    return dst;
}
extern "C" __attribute__((visibility("hidden"),noinline)) void *memcpy(void *dst,const void *src,size_t n) noexcept {
    volatile auto *d=static_cast<volatile uint8_t *>(dst);
    const auto *s=static_cast<const uint8_t *>(src);
    for (size_t i=0;i<n;++i) d[i]=s[i];
    return dst;
}

namespace pectin::hevc::service {
namespace {
using namespace pectin;
using v3d::CodecPin;
constexpr uint32_t max_sessions=4, max_queue=max_sessions*MH_MAX_BITSTREAMS, history=16;
static_assert(history==16);
constexpr uint32_t map_anywhere=1u, map_read_only=0x1000u;    // kIOMapAnywhere, kIOMapReadOnly
constexpr uint32_t fifo_bytes=MH_MAX_FIFO*8u, max_stream=16u<<20;
constexpr uint64_t max_wait_us=10000000u;
constexpr uint32_t abort_safe=2u;           // THREAD_ABORTSAFE: a killed client leaves
constexpr IOReturn not_permitted=IOReturn(0xe00002e2u);
static_assert(MH_BITSTREAM_BASE==guard && MH_BITSTREAM_BASE==HFE_MIN_IOVA && sizeof(uint64_t)*MH_MAX_FIFO==65536u);
static_assert(uint32_t(MH_MAX_FRAMES)<=uint32_t(HFE_MAX_SLOTS) && uint32_t(MH_MAX_REFS)==uint32_t(HFE_MAX_REFS));
static_assert(leaf==4096 && host_page==16384 && guard==65536 && pte_valid==(1u<<28));

struct Memory { IOMemoryDescriptor *md; uint8_t *cpu; size_t bytes; bool prepared; };
enum Content : uint8_t { none, waiting, good, failed };
struct Frame {
    CodecPin pin;
};
struct Stream {                         // a bitstream buffer and its one job
    CodecPin pin;
    uint32_t bytes;
    bool busy;
    uint32_t used, commands;
    uint64_t serial;
    Picture picture;
    hfe_write one[HFE_PHASE1_WRITES], two[HFE_PHASE2_WRITES];
};
struct Session {
    uintptr_t owner;
    uint32_t id, width, height, depth, frames, streams;
    bool open;
    uint32_t users;                     // calls and the job that use it unlocked
    Progress progress;
    Space space;
    hfe_buffers map;
    hfe_window source[MH_MAX_BITSTREAMS], fifo[MH_MAX_BITSTREAMS];
    Memory commands, prediction, coefficients, motion, tables;
    Frame frame[MH_MAX_FRAMES];
    Stream stream[MH_MAX_BITSTREAMS];
};
struct Entry { Session *s; uint32_t slot; };
struct State {
    IOLock *lock;                       // everything below and all Session fields
    IOLock *setup;                      // open and close, taken before lock
    Session *session[max_sessions];
    Entry queue[max_queue];
    uint32_t head, count, closers, opened;
    bool running, worker;
    uint64_t serial, done, errors, entropy_us, rebuild_us;
    uint8_t event, work;
} g;

struct Locked {
    Locked() noexcept { kpi_IOLockLock(g.lock); }
    ~Locked() noexcept { kpi_IOLockUnlock(g.lock); }
};
void changed() noexcept { kpi_IOLockWakeup(g.lock,&g.event,false); }
void put(const char *key,uint64_t v) noexcept {
    if (auto *pe=kpi_IOService_getPlatform()) kpi_IORegistryEntry_setPropU64(pe,key,v,64u);
}
constexpr uint64_t up(uint64_t v,uint64_t n) noexcept { return (v+n-1)/n*n; }

// ---- kernel memory ----
bool allocate(Memory &m,size_t bytes) noexcept {
    bytes=up(bytes,host_page);
    auto *d=kpi_IOBufferMemoryDescriptor_withOptions(kIOMemoryKernelUserShared|kIODirectionInOut,bytes,host_page);
    if (!d) return false;
    m={reinterpret_cast<IOMemoryDescriptor *>(d),nullptr,bytes,false};
    if (kpi_IOGeneralMemoryDescriptor_prepare(m.md,kIODirectionInOut)!=kIOReturnSuccess) return false;
    m.prepared=true;
    m.cpu=static_cast<uint8_t *>(kpi_IOBufferMemoryDescriptor_getBytesNoCopy(d));
    if (!m.cpu) return false;
    mem_zero(m.cpu,bytes);
    cpu_cache_clean_inv(m.cpu,bytes);
    return true;
}
void release(Memory &m) noexcept {
    if (!m.md) return;
    if (m.prepared) (void)kpi_IOGeneralMemoryDescriptor_complete(m.md,kIODirectionInOut);
    kpi_OSObject_release(reinterpret_cast<const OSObject *>(m.md));
    m={};
}

// ---- address space ----
// Buffers follow each other with at least 64 KiB of unmapped space between.
struct Plan {
    Session &s;
    bool leaves(IOMemoryDescriptor *md,uint64_t offset,uint64_t bytes,uint64_t iova,uint32_t flags) noexcept {
        auto *pte=reinterpret_cast<uint32_t *>(s.tables.cpu);
        for (uint64_t end=offset+bytes;offset<end;) {
            IOByteCount n=0;
            const uint64_t pa=kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(md,offset,&n,0x800u);
            const auto first=pectin_hevc_segment(pa,n,false);
            if (!first) return false;
            for (uint64_t k=0;k+leaf<=n && offset<end;k+=leaf,offset+=leaf,iova+=leaf)
                pte[iova/leaf]=(first+uint32_t(k/leaf))|flags;
        }
        return true;
    }
    bool map(const Mapping &m) noexcept {
        IOMemoryDescriptor *md;
        uint32_t flags=pte_write;
        switch (m.descriptor) {
        case Descriptor::stream: md=s.stream[m.index].pin.md; flags=0; break;
        case Descriptor::commands: md=s.commands.md; flags=0; break;
        case Descriptor::prediction: md=s.prediction.md; break;
        case Descriptor::coefficients: md=s.coefficients.md; break;
        case Descriptor::frame: md=s.frame[m.index].pin.md; break;
        case Descriptor::motion: md=s.motion.md; break;
        case Descriptor::done: return false;
        }
        return leaves(md,m.offset,m.bytes,m.start,flags);
    }
};
// The first call only measures, the second one writes the tables.
bool layout(Session &s,const struct hfe_sizes &z) noexcept {
    Layout cursor{};
    cursor.at=guard;
    cursor.frames=s.frames;
    cursor.streams=s.streams;
    for (uint32_t i=0;i<s.streams;++i) cursor.stream_bytes[i]=s.stream[i].bytes;
    Plan p{s};
    bool ok=true;
    for (;;) {
        const auto m=pectin_hevc_next(&cursor,&z,&s.map,&s.source,&s.fifo);
        if (m.descriptor==Descriptor::done) break;
        if (cursor.at>space_limit) ok=false;
        if (ok && s.tables.cpu) ok=p.map(m);
    }
    if (ok && !s.tables.cpu) s.space.count=cursor.tables;
    return ok;
}
bool tables(Session &s) noexcept {
    if (!allocate(s.tables,uint64_t(s.space.count)*leaf)) return false;
    for (uint32_t i=0;i<s.space.count;++i) {
        IOByteCount n=0;
        const uint64_t pa=kpi_IOGeneralMemoryDescriptor_getPhysicalSegment(s.tables.md,uint64_t(i)*leaf,&n,0x800u);
        const auto entry=pectin_hevc_segment(pa,n,true);
        if (!entry) return false;
        s.space.l1[i]=entry;
    }
    return true;
}

// ---- life of a session ----
void destroy(Session *s) noexcept {
    const bool keep=s->space.reachable;
    for (auto &f:s->frame) if (f.pin.handle) v3d::codec_unpin(f.pin,keep);
    for (auto &b:s->stream) if (b.pin.handle) v3d::codec_unpin(b.pin,keep);
    if (keep) return;       // the decoder may still write. Everything stays until reboot
    release(s->tables); release(s->motion); release(s->coefficients);
    release(s->prediction); release(s->commands);
    kpi_IOFreeData(s,sizeof(Session));
}
Session *find(uintptr_t owner,uint64_t id) noexcept {
    for (auto *s:g.session) if (s && s->open && s->owner==owner && s->id==id) return s;
    return nullptr;
}
void finish(Session &s,Stream &b,uint32_t state,uint32_t us) noexcept {
    pectin_hevc_finish(&s.progress,&b.picture,{b.serial,state,us});
    b.busy=false;
    (state==MH_DONE ? g.done : g.errors)++;
    changed();
}
void worker(void *) noexcept;
IOReturn open_session(uintptr_t owner,const mh_open &in,uint64_t &id) noexcept {
    struct hfe_sizes z;
    if (!pectin_hevc_open(in.version,in.frames,in.bitstreams,in.width,in.height,in.depth,&z))
        return kIOReturnBadArgument;
    uint32_t slot=0;
    {
        Locked l;
        while (slot<max_sessions && g.session[slot]) ++slot;
    }
    if (!engine::usable()) return kIOReturnOffline;
    if (slot==max_sessions) return kIOReturnNoResources;
    if (!engine::healthy()) return kIOReturnNotReady;
    auto *s=static_cast<Session *>(kpi_IOMallocData(sizeof(Session)));
    if (!s) return kIOReturnNoMemory;
    mem_zero(s,sizeof(Session));
    const auto fail=[s](IOReturn r) noexcept { destroy(s); return r; };
    s->owner=owner;
    s->width=in.width; s->height=in.height; s->depth=in.depth;
    s->frames=in.frames; s->streams=in.bitstreams;
    for (uint32_t i=0;i<in.frames;++i)      // a second use of a handle is refused here
        if (!v3d::codec_pin(in.frame_bo[i],owner,z.output,s->frame[i].pin)) return fail(not_permitted);
    for (uint32_t i=0;i<in.bitstreams;++i) {
        auto &b=s->stream[i];
        if (!v3d::codec_pin(in.bitstream_bo[i],owner,leaf,b.pin)) return fail(not_permitted);
        b.bytes=b.pin.bytes<max_stream ? uint32_t(b.pin.bytes) : max_stream;
    }
    if (!allocate(s->commands,fifo_bytes*MH_MAX_BITSTREAMS+host_page) || !allocate(s->prediction,z.prediction) ||
        !allocate(s->coefficients,z.coefficients) || !allocate(s->motion,in.frames*up(z.motion,host_page)))
        return fail(kIOReturnNoMemory);
    if (!layout(*s,z)) return fail(kIOReturnNoResources);
    if (!tables(*s) || !layout(*s,z)) return fail(kIOReturnNoMemory);
    cpu_cache_clean_inv(s->tables.cpu,s->tables.bytes);
    // Frames were zeroed when they were made. A client that mapped one may have
    // written since, so nothing dirty may be left over.
    for (uint32_t i=0;i<s->frames;++i) if (*s->frame[i].pin.mapped) cpu_cache_clean_inv(s->frame[i].pin.cpu,s->frame[i].pin.bytes);
    if (!g.worker && !(g.worker=kpi_IOCreateThread(worker,nullptr)!=nullptr)) return fail(kIOReturnNoResources);
    // The worker is idle here only if no other session runs. The first start
    // happens before any session exists, later ones do not touch hardware.
    if (!engine::start()) return fail(engine::usable() ? kIOReturnNotReady : kIOReturnOffline);
    Locked l;
    s->id=id=uint64_t((++g.opened&0x3fffffffu)<<2|slot);
    s->open=true;
    g.session[slot]=s;
    return kIOReturnSuccess;
}
// Caller holds setup. The session is out of the table and idle afterwards.
void close_session(Session *s) noexcept {
    kpi_IOLockLock(g.lock);
    s->open=false;
    uint32_t kept=0;
    for (uint32_t i=0;i<g.count;++i) {
        const auto e=g.queue[(g.head+i)%max_queue];
        if (e.s==s) finish(*s,s->stream[e.slot],MH_ERROR,0);
        else g.queue[(g.head+kept++)%max_queue]=e;
    }
    g.count=kept;
    ++g.closers;            // the worker starts nothing new
    changed();
    while (s->users || g.running) (void)kpi_IOLockSleep(g.lock,&g.event,kThreadUnint);
    for (auto &p:g.session) if (p==s) p=nullptr;
    kpi_IOLockUnlock(g.lock);
    (void)engine::isolate(s->space);
    destroy(s);
    kpi_IOLockLock(g.lock);
    --g.closers;
    const uint64_t v[]={g.done,g.errors,g.entropy_us,g.rebuild_us};
    kpi_IOLockWakeup(g.lock,&g.work,true);
    kpi_IOLockUnlock(g.lock);
    put("Pi5HEVCDone",v[0]); put("Pi5HEVCErrors",v[1]);
    put("Pi5HEVCEntropyUs",v[2]); put("Pi5HEVCRebuildUs",v[3]);
}

// ---- the one job ----
void worker(void *) noexcept {
    kpi_IOLockLock(g.lock);
    for (;;) {
        while (!g.count || g.closers) (void)kpi_IOLockSleep(g.lock,&g.work,kThreadUnint);
        const auto e=g.queue[g.head];
        g.head=(g.head+1)%max_queue;
        --g.count;
        auto &s=*e.s;
        auto &b=s.stream[e.slot];
        if (!engine::usable()) { finish(s,b,MH_DEAD,0); continue; }
        // A reference may have failed after this job was accepted.
        if (!pectin_hevc_begin(&s.progress,&b.picture)) { finish(s,b,MH_ERROR,0); continue; }
        auto &f=s.frame[b.picture.frame];
        g.running=true;
        ++s.users;
        kpi_IOLockUnlock(g.lock);

        // Nothing dirty may be written back over the new picture, and the
        // decoder must see what the client and we wrote.
        if (*f.pin.mapped) cpu_cache_clean_inv(f.pin.cpu,f.pin.bytes);
        cpu_cache_clean_inv(b.pin.cpu,up(b.used,64));
        cpu_cache_clean_inv(s.commands.cpu+e.slot*fifo_bytes,b.commands*8ull);
        Took t;
        const auto r=engine::run(s.space,b.one,b.two,b.commands,t);
        // Lines read ahead while the decoder was writing are stale.
        if (r==Ran::done && *f.pin.mapped) hw::bus::pectin_hevc_acquire(f.pin.cpu,f.pin.bytes);

        kpi_IOLockLock(g.lock);
        g.running=false;
        --s.users;
        g.entropy_us+=t.entropy;
        g.rebuild_us+=t.rebuild;
        finish(s,b,r==Ran::done ? MH_DONE : r==Ran::dead ? MH_DEAD : MH_ERROR,t.total);
    }
}

// ---- submit ----
#ifndef HEVC_COPIED
#define HEVC_COPIED(a,at)               // host tests change the client's copy here
#endif
// Inline or, over 4096 bytes, a descriptor. Each byte is read once. The
// descriptor is mapped and not read with IOMemoryDescriptor::readBytes: on the
// Pi 5 that froze the whole machine whenever a copy reached the end of a page.
struct Source {
    IOExternalMethodArguments &a;
    const uint8_t *from=nullptr;
    size_t size=0;
    IOMemoryMap *map=nullptr;
    bool wired=false;
    explicit Source(IOExternalMethodArguments &args) noexcept : a(args) {
        if (!a.structureInputDescriptor) {
            from=static_cast<const uint8_t *>(a.structureInput);
            size=from ? a.structureInputSize : 0;
        } else if (!a.structureInputSize) {
            wired=kpi_IOGeneralMemoryDescriptor_prepare(a.structureInputDescriptor,kIODirectionOut)==kIOReturnSuccess;
            if (wired) map=kpi_IOMemoryDescriptor_map(a.structureInputDescriptor,map_anywhere|map_read_only);
            if (map) from=reinterpret_cast<const uint8_t *>(kpi_IOMemoryMap_getVirtualAddress(map));
            if (from) size=kpi_IOMemoryDescriptor_getLength(a.structureInputDescriptor);
        }
    }
    ~Source() noexcept {
        if (map) kpi_OSObject_release(reinterpret_cast<const OSObject *>(map));
        if (wired)
            (void)kpi_IOGeneralMemoryDescriptor_complete(a.structureInputDescriptor,kIODirectionOut);
    }
    bool copy(size_t at,void *to,size_t n) noexcept {
        if (at>size || n>size-at) return false;
        mem_copy(to,from+at,n);
        HEVC_COPIED(a,at);
        return true;
    }
};
// Works only on kernel copies: the job by value and the FIFO in b's buffer.
bool accept(Session &s,uint32_t slot,const mh_job &j) noexcept {
    auto &b=s.stream[slot];
    auto *fifo=reinterpret_cast<uint64_t *>(s.commands.cpu+slot*fifo_bytes);
    const Decode decode{s.width,s.height,s.depth,s.frames,s.source[slot].iova,s.fifo[slot]};
    if (!pectin_hevc_accept(&j,&decode,&s.map,fifo,&b.picture,&b.one,&b.two)) return false;
    b.used=j.bitstream_bytes;
    b.commands=j.fifo_entries;
    return true;
}
IOReturn submit(uintptr_t owner,IOExternalMethodArguments &a,uint64_t &serial) noexcept {
    Source in(a);
    if (a.structureInputDescriptor && !in.from && !a.structureInputSize) return kIOReturnNoResources;    // try again
    mh_job j;
    if (!in.copy(0,&j,sizeof(j)) || !pectin_hevc_submission(&j,in.size)) return kIOReturnBadArgument;
    Session *s;
    {
        Locked l;
        if (!engine::usable()) return kIOReturnOffline;
        if (!(s=find(owner,j.session))) return kIOReturnNotOpen;
        if (j.bitstream>=s->streams || j.bitstream_bytes>s->stream[j.bitstream].bytes) return kIOReturnBadArgument;
        if (s->stream[j.bitstream].busy) return kIOReturnBusy;
        s->stream[j.bitstream].busy=true;
        ++s->users;         // keeps the session while the copy may sleep
    }
    auto &b=s->stream[j.bitstream];
    const bool fine=in.copy(sizeof(j),s->commands.cpu+j.bitstream*fifo_bytes,j.fifo_entries*8ull) &&
        accept(*s,j.bitstream,j);
    Locked l;
    --s->users;
    auto r=kIOReturnSuccess;
    if (!fine) r=kIOReturnBadArgument;
    else if (!s->open) r=kIOReturnNotOpen;
    else if (!engine::usable()) r=kIOReturnOffline;
    if (!r && !pectin_hevc_enqueue(&s->progress,&b.picture,g.serial+1)) r=kIOReturnNotReady;
    if (r) { b.busy=false; changed(); return r; }
    // Jobs run strictly in this order, one at a time. So a frame is rewritten
    // only after its own last job and every job accepted to read it.
    b.serial=serial=++g.serial;
    g.queue[(g.head+g.count++)%max_queue]={s,j.bitstream};
    kpi_IOLockWakeup(g.lock,&g.work,true);
    return kIOReturnSuccess;
}
IOReturn wait(uintptr_t owner,uint64_t id,uint64_t serial,uint64_t timeout,uint64_t &state,uint64_t &us) noexcept {
    uint64_t deadline=0,now=0;
    kpi_nanoseconds_to_absolutetime((timeout<max_wait_us ? timeout : max_wait_us)*1000u,&deadline);
    kpi_clock_get_uptime(&now);
    deadline+=now;
    Locked l;
    for (;;) {
        auto *s=find(owner,id);     // again after every sleep: it may be closed
        if (!s) return kIOReturnNotOpen;
        const auto completion=pectin_hevc_completion(&s->progress,serial);
        if (!completion.serial) return kIOReturnBadArgument;
        state=completion.state;
        us=completion.micros;
        if (state!=MH_PENDING || !timeout) return kIOReturnSuccess;
        kpi_clock_get_uptime(&now);
        if (now>=deadline) return kIOReturnSuccess;     // still MH_PENDING, ask again
        const int w=kpi_IOLockSleepDeadline(g.lock,&g.event,deadline,abort_safe);
        if (w!=kThreadAwakened && w!=kThreadTimedOut) return kIOReturnAborted;
    }
}
struct Setup {
    Setup() noexcept { kpi_IOLockLock(g.setup); }
    ~Setup() noexcept { kpi_IOLockUnlock(g.setup); }
};
} // namespace

bool init() noexcept {
    if (!g.lock) g.lock=kpi_IOLockAlloc();
    if (!g.setup) g.setup=kpi_IOLockAlloc();
    return g.lock && g.setup;
}
void close_owner(uintptr_t owner) noexcept {
    if (!g.lock || !g.setup || !owner) return;
    Setup one;
    for (;;) {
        Session *s=nullptr;
        {
            Locked l;
            for (auto *x:g.session) if (x && x->owner==owner) s=x;
        }
        if (!s) return;
        close_session(s);
    }
}
IOReturn call(uintptr_t owner,uint32_t selector,IOExternalMethodArguments &a) noexcept {
    if (!g.lock || !g.setup || !owner) return kIOReturnUnsupported;
    const auto *in=a.scalarInput;
    auto *out=a.scalarOutput;
    if (selector<MH_SEL_QUERY || selector>MH_SEL_CLOSE) return kIOReturnUnsupported;
    const Request request{a.scalarInputCount,a.structureInputSize,a.scalarOutputCount,a.structureOutputSize,
                          a.asyncWakePort!=0,in!=nullptr,a.structureInput!=nullptr,a.structureInputDescriptor!=nullptr,
                          out!=nullptr,a.structureOutput!=nullptr,a.structureOutputDescriptor!=nullptr};
    if (!pectin_hevc_request(selector,&request)) return kIOReturnBadArgument;
    switch (selector) {
        case MH_SEL_QUERY: {
            // Clients take 0 for a decoder that is gone for good. Being warm or
            // having four sessions already is answered by OPEN.
            const mh_caps c={MH_VERSION,engine::usable() && engine::suitable(),HFE_MAX_SIDE,HFE_MAX_SIDE,
                             HFE_MAX_LUMA,10,max_sessions,0};
            mem_copy(a.structureOutput,&c,sizeof(c));
            return kIOReturnSuccess;
        }
        case MH_SEL_OPEN: {
            mh_open o;
            mem_copy(&o,a.structureInput,sizeof(o));
            Setup one;
            return open_session(owner,o,out[0]);
        }
        case MH_SEL_SUBMIT:
            return submit(owner,a,out[0]);
        case MH_SEL_WAIT:
            return wait(owner,in[0],in[1],in[2],out[0],out[1]);
        case MH_SEL_CLOSE: {
            Setup one;
            Session *s;
            {
                Locked l;
                s=find(owner,in[0]);
            }
            if (!s) return kIOReturnNotOpen;
            close_session(s);
            return kIOReturnSuccess;
        }
        default: return kIOReturnUnsupported;
    }
}
} // namespace pectin::hevc::service
