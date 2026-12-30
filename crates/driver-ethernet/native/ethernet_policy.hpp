#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::eth::gem {

// The native driver retains its lock and volatile DMA ring. Rust borrows
// mapped fragment addresses only until the head descriptor is published.
struct Fragment;

struct Receive {
    uint32_t low, high;
};

struct Transmit {
    unsigned slot;
    uint32_t low, high, status;
};

struct PacketMap {
    void *context;
    void *(*next)(void *, void *) noexcept;
    size_t (*length)(void *, void *) noexcept;
    uint64_t (*address)(void *, void *, size_t) noexcept;
};

struct TxControl {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
};

struct Producer {
    PacketMap mapping;
    uint64_t (*copy)(void *, void *, unsigned) noexcept;
    void (*write)(void *, Transmit, bool) noexcept;
    void (*stall)(void *) noexcept;
    void (*commit)(void *, unsigned, bool, unsigned) noexcept;
    void (*mark_pending)(void *) noexcept;
    void (*sent)(void *) noexcept;
    TxControl regs;
};

enum class Queued : uint8_t { sent, full, dropped };

struct Submission {
    unsigned next, count;
    bool linear;
    Queued result;
};

struct Completed {
    void *packet;
    unsigned descriptors;
    bool linear;
};

struct Consumer {
    void *context;
    uint32_t (*status)(void *, unsigned) noexcept;
    Completed (*take)(void *, unsigned) noexcept;
    void (*reset)(void *, unsigned, uint32_t) noexcept;
    void (*release)(void *, void *) noexcept;
    const TxControl *ack;
    void (*acquire)() noexcept;
    void (*publish)() noexcept;
};

struct Position {
    unsigned head, tail, mask;
    uint32_t base;
};

struct Recovery {
    void *context;
    void (*wake)(void *) noexcept;
    bool (*pending)(void *) noexcept;
    Position (*clear_pending)(void *) noexcept;
    TxControl regs;
};

static_assert(sizeof(Receive) == 8 && alignof(Receive) == 4);
static_assert(offsetof(Receive, low) == 0 && offsetof(Receive, high) == 4);
static_assert(sizeof(Transmit) == 16 && alignof(Transmit) == 4);
static_assert(offsetof(Transmit, slot) == 0 && offsetof(Transmit, low) == 4);
static_assert(offsetof(Transmit, high) == 8 && offsetof(Transmit, status) == 12);
static_assert(sizeof(PacketMap) == 32 && alignof(PacketMap) == 8);
static_assert(offsetof(PacketMap, context) == 0 && offsetof(PacketMap, next) == 8);
static_assert(offsetof(PacketMap, length) == 16 && offsetof(PacketMap, address) == 24);
static_assert(sizeof(TxControl) == 24 && alignof(TxControl) == 8);
static_assert(offsetof(TxControl, context) == 0 && offsetof(TxControl, read) == 8 && offsetof(TxControl, write) == 16);
static_assert(sizeof(Producer) == 104 && alignof(Producer) == 8);
static_assert(offsetof(Producer, mapping) == 0 && offsetof(Producer, copy) == 32 && offsetof(Producer, write) == 40);
static_assert(offsetof(Producer, stall) == 48 && offsetof(Producer, commit) == 56);
static_assert(offsetof(Producer, mark_pending) == 64 && offsetof(Producer, sent) == 72);
static_assert(offsetof(Producer, regs) == 80);
static_assert(sizeof(Queued) == 1 && uint8_t(Queued::sent) == 0);
static_assert(uint8_t(Queued::full) == 1 && uint8_t(Queued::dropped) == 2);
static_assert(sizeof(Submission) == 12 && alignof(Submission) == 4);
static_assert(offsetof(Submission, next) == 0 && offsetof(Submission, count) == 4);
static_assert(offsetof(Submission, linear) == 8 && offsetof(Submission, result) == 9);
static_assert(sizeof(Completed) == 16 && alignof(Completed) == 8);
static_assert(offsetof(Completed, packet) == 0 && offsetof(Completed, descriptors) == 8 &&
              offsetof(Completed, linear) == 12);
static_assert(sizeof(Consumer) == 64 && alignof(Consumer) == 8);
static_assert(offsetof(Consumer, context) == 0 && offsetof(Consumer, status) == 8 &&
              offsetof(Consumer, take) == 16 && offsetof(Consumer, reset) == 24 &&
              offsetof(Consumer, release) == 32);
static_assert(offsetof(Consumer, ack) == 40 && offsetof(Consumer, acquire) == 48 && offsetof(Consumer, publish) == 56);
static_assert(sizeof(Position) == 16 && alignof(Position) == 4);
static_assert(offsetof(Position, head) == 0 && offsetof(Position, tail) == 4);
static_assert(offsetof(Position, mask) == 8 && offsetof(Position, base) == 12);
static_assert(sizeof(Recovery) == 56 && alignof(Recovery) == 8);
static_assert(offsetof(Recovery, context) == 0 && offsetof(Recovery, wake) == 8);
static_assert(offsetof(Recovery, pending) == 16 && offsetof(Recovery, clear_pending) == 24);
static_assert(offsetof(Recovery, regs) == 32);

extern "C" {
Submission pectin_ethernet_submit(const Producer *, void *, unsigned length, Fragment *, unsigned capacity,
                                 unsigned head, unsigned tail, unsigned mask, bool busy) noexcept;
unsigned pectin_ethernet_reclaim(const Consumer *, unsigned *tail, unsigned head, unsigned mask, bool *busy) noexcept;
bool pectin_ethernet_valid_length(uint64_t bytes) noexcept;
void pectin_ethernet_recover(const Recovery *, unsigned completed, bool stalled) noexcept;
}

template<class Packet, class Port>
PacketMap packet_map(Port &port) noexcept {
    return {
        &port,
        [](void *ctx, void *part) noexcept -> void * {
            return static_cast<Port *>(ctx)->next(static_cast<Packet>(part));
        },
        [](void *ctx, void *part) noexcept -> size_t {
            return static_cast<Port *>(ctx)->length(static_cast<Packet>(part));
        },
        [](void *ctx, void *part, size_t bytes) noexcept {
            return static_cast<Port *>(ctx)->map(static_cast<Packet>(part), bytes);
        },
    };
}

template<class Registers>
TxControl tx_control(Registers &regs) noexcept {
    return {
        &regs,
        [](void *ctx, uint32_t offset) noexcept { return static_cast<Registers *>(ctx)->rd32(offset); },
        [](void *ctx, uint32_t offset, uint32_t value) noexcept {
            static_cast<Registers *>(ctx)->wr32(offset, value);
        },
    };
}

template<class Packet, class Port, unsigned Capacity>
Submission submit(Port &port, const TxControl &regs, Packet packet, unsigned length, Fragment (&parts)[Capacity],
                  unsigned head, unsigned tail, unsigned mask, bool busy) noexcept {
    static_assert(Capacity > 0);
    const Producer producer{
        packet_map<Packet>(port),
        [](void *ctx, void *packet, unsigned length) noexcept {
            return static_cast<Port *>(ctx)->copy(static_cast<Packet>(packet), length);
        },
        [](void *ctx, Transmit words, bool first) noexcept {
            static_cast<Port *>(ctx)->write(words, first);
        },
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->stall(); },
        [](void *ctx, unsigned count, bool linear, unsigned next) noexcept {
            static_cast<Port *>(ctx)->commit(count, linear, next);
        },
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->mark_pending(); },
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->sent(); },
        regs,
    };
    return pectin_ethernet_submit(&producer, packet, length, parts, Capacity, head, tail, mask, busy);
}

template<class Entry, class Fence>
void write_tx(Entry *ring, Transmit words, bool first, Fence &store) noexcept {
    auto &entry = ring[words.slot];
    entry.low = words.low;
    entry.high = words.high;
    entry.reserved = 0;
    if (first) store();
    entry.status = words.status;
}

template<class Release>
struct TxCompletion {
    Release release;
    const TxControl *ack;
    void (*acquire)() noexcept;
    void (*publish)() noexcept;
};

template<class Entry, class Meta, class Release>
unsigned reclaim(Entry *ring, Meta *records, unsigned &tail, unsigned head, unsigned mask,
                 bool &linear_busy, TxCompletion<Release> &ops) noexcept {
    struct Context {
        Entry *ring;
        Meta *records;
        Release &release;
    } context{ring, records, ops.release};
    const Consumer consumer{
        &context,
        [](void *ctx, unsigned slot) noexcept { return static_cast<Context *>(ctx)->ring[slot].status; },
        [](void *ctx, unsigned slot) noexcept {
            auto &record = static_cast<Context *>(ctx)->records[slot];
            const Completed packet{record.mbuf, record.desc_count, record.uses_tx_lin};
            record = {};
            return packet;
        },
        [](void *ctx, unsigned slot, uint32_t status) noexcept {
            static_cast<Context *>(ctx)->ring[slot].status = status;
        },
        [](void *ctx, void *mbuf) noexcept {
            static_cast<Context *>(ctx)->release(static_cast<decltype(Meta::mbuf)>(mbuf));
        },
        ops.ack, ops.acquire, ops.publish,
    };
    return pectin_ethernet_reclaim(&consumer, &tail, head, mask, &linear_busy);
}

struct PageOps {
    void *context;
    bool (*allocate)(void *, unsigned, bool) noexcept;
    bool (*prepare)(void *, unsigned, bool) noexcept;
};

struct RingOps {
    void *context;
    void (*park)(void *, uint32_t, uint32_t) noexcept;
    void (*reset_tx)(void *, unsigned, uint32_t) noexcept;
    void (*finish_tx)(void *) noexcept;
    uint64_t (*allocate_rx)(void *, unsigned) noexcept;
    void (*arm_rx)(void *, unsigned, Receive) noexcept;
};

struct QueueOps {
    void *context;
    void (*configure)(void *, uint32_t, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
};

static_assert(sizeof(PageOps) == 24 && alignof(PageOps) == 8);
static_assert(offsetof(PageOps, context) == 0 && offsetof(PageOps, allocate) == 8 && offsetof(PageOps, prepare) == 16);
static_assert(sizeof(RingOps) == 48 && alignof(RingOps) == 8);
static_assert(offsetof(RingOps, context) == 0 && offsetof(RingOps, park) == 8);
static_assert(offsetof(RingOps, reset_tx) == 16 && offsetof(RingOps, finish_tx) == 24);
static_assert(offsetof(RingOps, allocate_rx) == 32 && offsetof(RingOps, arm_rx) == 40);
static_assert(sizeof(QueueOps) == 24 && alignof(QueueOps) == 8);
static_assert(offsetof(QueueOps, context) == 0 && offsetof(QueueOps, configure) == 8 && offsetof(QueueOps, write) == 16);

extern "C" {
bool pectin_ethernet_allocate(const PageOps *) noexcept;
bool pectin_ethernet_initialize(const RingOps *, unsigned rx_mask, unsigned tx_mask) noexcept;
uint32_t pectin_ethernet_program(const QueueOps *, uint64_t rx, uint64_t tx, uint64_t parked,
                                 uint32_t dcfg6, unsigned buffer_bytes) noexcept;
}

template<class Memory, class Owner>
bool allocate(Memory &memory, Owner *owners, void **mapped, uint64_t *addresses) {
    struct Context {
        Memory &memory;
        Owner *owners;
        void **mapped;
        uint64_t *addresses;
    } context{memory, owners, mapped, addresses};
    const PageOps pages{
        &context,
        [](void *ctx, unsigned index, bool uncached) noexcept {
            auto &p = *static_cast<Context *>(ctx);
            p.owners[index] = p.memory.allocate(uncached);
            return p.owners[index] != 0;
        },
        [](void *ctx, unsigned index, bool uncached) noexcept {
            auto &p = *static_cast<Context *>(ctx);
            p.mapped[index] = p.memory.prepare(p.owners[index], p.addresses[index], uncached);
            return p.mapped[index] != nullptr;
        },
    };
    return pectin_ethernet_allocate(&pages);
}

template<class Port>
bool initialize(Port &port, unsigned rx_mask, unsigned tx_mask) noexcept {
    const RingOps rings{
        &port,
        [](void *ctx, uint32_t rx, uint32_t tx) noexcept { static_cast<Port *>(ctx)->park(rx, tx); },
        [](void *ctx, unsigned slot, uint32_t status) noexcept { static_cast<Port *>(ctx)->reset_tx(slot, status); },
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->finish_tx(); },
        [](void *ctx, unsigned slot) noexcept { return static_cast<Port *>(ctx)->allocate_rx(slot); },
        [](void *ctx, unsigned slot, Receive words) noexcept { static_cast<Port *>(ctx)->arm_rx(slot, words); },
    };
    return pectin_ethernet_initialize(&rings, rx_mask, tx_mask);
}

template<class Device>
uint32_t program(Device &device, uint64_t rx, uint64_t tx, uint64_t parked, uint32_t dcfg6, unsigned buffer_bytes) {
    const QueueOps regs{
        &device,
        [](void *ctx, uint32_t pipeline, uint32_t dma) noexcept {
            static_cast<Device *>(ctx)->configure(pipeline, dma);
        },
        [](void *ctx, uint32_t offset, uint32_t data) noexcept { static_cast<Device *>(ctx)->wr32(offset, data); },
    };
    return pectin_ethernet_program(&regs, rx, tx, parked, dcfg6, buffer_bytes);
}

enum class Operation : uint32_t { write = 1, read = 2 };

struct Mdio {
    void *context;
    void (*lock)(void *) noexcept;
    void (*unlock)(void *) noexcept;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    void (*delay)(void *, uint32_t) noexcept;
};

static_assert(sizeof(Mdio) == 48 && alignof(Mdio) == 8);
static_assert(offsetof(Mdio, context) == 0 && offsetof(Mdio, lock) == 8);
static_assert(offsetof(Mdio, unlock) == 16 && offsetof(Mdio, read) == 24);
static_assert(offsetof(Mdio, write) == 32 && offsetof(Mdio, delay) == 40);

template<class Port>
Mdio mdio(Port &port) noexcept {
    return {
        &port,
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->lock(); },
        [](void *ctx) noexcept { static_cast<Port *>(ctx)->unlock(); },
        [](void *ctx, uint32_t offset) noexcept { return static_cast<Port *>(ctx)->read(offset); },
        [](void *ctx, uint32_t offset, uint32_t value) noexcept { static_cast<Port *>(ctx)->write(offset, value); },
        [](void *ctx, uint32_t us) noexcept { static_cast<Port *>(ctx)->delay(us); },
    };
}

struct Probe {
    uint32_t address, id;
    bool responding;
};

struct Setup {
    uint16_t previous, restarted, advertised, ctrl1000, misc, clock;
    bool rx_skew, tx_delay;
};

struct Mode {
    uint32_t mbps;
    bool full;
};

struct LinkState {
    Mode mode;
    bool known, responding, up;
};

struct Link {
    Mdio bus;
    void (*response)(void *, bool, uint16_t) noexcept;
    void (*publish)(void *, Mode, bool) noexcept;
    bool (*promiscuous)(void *) noexcept;
    void (*apply)(void *, uint32_t, uint64_t) noexcept;
    bool (*reserve_log)(void *) noexcept;
    void (*log)(void *, uint16_t, uint16_t, uint16_t, uint16_t) noexcept;
    void (*event)(bool) noexcept;
    void (*initial)(void *, uint16_t, bool) noexcept;
};

struct Checksum {
    unsigned flags, sum;
};

static_assert(sizeof(Probe) == 12 && alignof(Probe) == 4);
static_assert(offsetof(Probe, address) == 0 && offsetof(Probe, id) == 4 && offsetof(Probe, responding) == 8);
static_assert(sizeof(Setup) == 14 && alignof(Setup) == 2);
static_assert(offsetof(Setup, previous) == 0 && offsetof(Setup, restarted) == 2);
static_assert(offsetof(Setup, advertised) == 4 && offsetof(Setup, ctrl1000) == 6);
static_assert(offsetof(Setup, misc) == 8 && offsetof(Setup, clock) == 10);
static_assert(offsetof(Setup, rx_skew) == 12 && offsetof(Setup, tx_delay) == 13);
static_assert(sizeof(Mode) == 8 && alignof(Mode) == 4 && offsetof(Mode, mbps) == 0 && offsetof(Mode, full) == 4);
static_assert(sizeof(LinkState) == 12 && alignof(LinkState) == 4);
static_assert(offsetof(LinkState, mode) == 0 && offsetof(LinkState, known) == 8);
static_assert(offsetof(LinkState, responding) == 9 && offsetof(LinkState, up) == 10);
static_assert(sizeof(Link) == 112 && alignof(Link) == 8);
static_assert(offsetof(Link, bus) == 0 && offsetof(Link, response) == 48);
static_assert(offsetof(Link, publish) == 56 && offsetof(Link, promiscuous) == 64);
static_assert(offsetof(Link, apply) == 72 && offsetof(Link, reserve_log) == 80);
static_assert(offsetof(Link, log) == 88 && offsetof(Link, event) == 96);
static_assert(offsetof(Link, initial) == 104);
static_assert(sizeof(Checksum) == 8 && alignof(Checksum) == 4 && offsetof(Checksum, sum) == 4);

extern "C" {
int32_t pectin_ethernet_access(const Mdio *, uint32_t op, uint32_t phy, uint32_t reg, uint16_t data) noexcept;
Probe pectin_ethernet_probe(const Mdio *, unsigned address) noexcept;
Setup pectin_ethernet_configure(const Mdio *, unsigned address) noexcept;
void pectin_ethernet_poll(const Link *, unsigned address, LinkState previous, bool worker) noexcept;
uint32_t pectin_ethernet_configuration(Mode link, bool promiscuous) noexcept;
}

inline int access(const Mdio &bus, Operation op, unsigned phy, unsigned reg, uint16_t data = 0) noexcept {
    return pectin_ethernet_access(&bus, uint32_t(op), phy, reg, data);
}
inline uint32_t configuration(Mode link, bool promiscuous) noexcept {
    return pectin_ethernet_configuration(link, promiscuous);
}

struct Delivery {
    unsigned bytes, payload;
    Checksum checked;
};

struct Batch {
    unsigned taken, packets, bytes, errors, dropped;
};

struct Receiver {
    void *context;
    void (*acquire)(void *) noexcept;
    uint32_t (*low)(void *, unsigned) noexcept;
    uint32_t (*status)(void *, unsigned) noexcept;
    uint64_t (*replace)(void *, unsigned, Delivery) noexcept;
    uint64_t (*recycle)(void *, unsigned, bool) noexcept;
    void (*write)(void *, unsigned, Receive) noexcept;
    void (*append)(void *) noexcept;
};

static_assert(sizeof(Delivery) == 16 && alignof(Delivery) == 4);
static_assert(offsetof(Delivery, bytes) == 0 && offsetof(Delivery, payload) == 4 && offsetof(Delivery, checked) == 8);
static_assert(sizeof(Batch) == 20 && alignof(Batch) == 4);
static_assert(offsetof(Batch, taken) == 0 && offsetof(Batch, packets) == 4 && offsetof(Batch, bytes) == 8);
static_assert(offsetof(Batch, errors) == 12 && offsetof(Batch, dropped) == 16);
static_assert(sizeof(Receiver) == 64 && alignof(Receiver) == 8);
static_assert(offsetof(Receiver, context) == 0 && offsetof(Receiver, acquire) == 8);
static_assert(offsetof(Receiver, low) == 16 && offsetof(Receiver, status) == 24);
static_assert(offsetof(Receiver, replace) == 32 && offsetof(Receiver, recycle) == 40);
static_assert(offsetof(Receiver, write) == 48 && offsetof(Receiver, append) == 56);

extern "C" Batch pectin_ethernet_drain(const Receiver *, unsigned *cursor, unsigned mask,
                                       unsigned budget, unsigned capacity) noexcept;

template<class Entry, class Fence>
void write_rx(Entry &entry, Receive words, Fence &store) noexcept {
    entry.status = 0;
    entry.high = words.high;
    entry.reserved = 0;
    store();
    // GEM owns the buffer as soon as the low word clears RX_USED.
    entry.low = words.low;
    store();
}

template<class Entry, class Port>
unsigned drain_batch(Entry *ring, unsigned &cursor, unsigned mask, unsigned budget, unsigned capacity, Port &port) {
    struct Context {
        Entry *ring;
        Port &port;
    } context{ring, port};
    const Receiver receiver{
        &context,
        [](void *ctx) noexcept { static_cast<Context *>(ctx)->port.acquire(); },
        [](void *ctx, unsigned slot) noexcept { return static_cast<Context *>(ctx)->ring[slot].low; },
        [](void *ctx, unsigned slot) noexcept { return static_cast<Context *>(ctx)->ring[slot].status; },
        [](void *ctx, unsigned slot, Delivery packet) noexcept {
            return static_cast<Context *>(ctx)->port.replace(slot, packet);
        },
        [](void *ctx, unsigned slot, bool dropped) noexcept {
            return static_cast<Context *>(ctx)->port.reuse(slot, dropped);
        },
        [](void *ctx, unsigned slot, Receive words) noexcept {
            auto &batch = *static_cast<Context *>(ctx);
            auto store = [&] { batch.port.store(); };
            write_rx(batch.ring[slot], words, store);
        },
        [](void *ctx) noexcept { static_cast<Context *>(ctx)->port.append(); },
    };
    const auto batch = pectin_ethernet_drain(&receiver, &cursor, mask, budget, capacity);
    port.finish(batch);
    return batch.taken;
}

} // namespace pectin::eth::gem

namespace pectin::eth::iface {

enum class Operation : int32_t { Delegate = 0, Flags = 1, Mtu = 2, Address = 3, Acknowledge = 4, Media = 5 };

struct Request {
    Operation operation;
    unsigned pointerOffset, pointerWidth;
};

struct FlagChange {
    bool filter, engine, promiscuous, running;
};

struct Media {
    int selected, mask, status, active, count;
};

struct MediaReport {
    Media media;
    int copyCount, result;
};

static_assert(sizeof(unsigned long) == 8 && sizeof(Operation) == 4);
static_assert(sizeof(Request) == 12 && alignof(Request) == 4);
static_assert(offsetof(Request, pointerOffset) == 4 && offsetof(Request, pointerWidth) == 8);
static_assert(sizeof(FlagChange) == 4 && alignof(FlagChange) == 1);
static_assert(offsetof(FlagChange, engine) == 1 && offsetof(FlagChange, promiscuous) == 2);
static_assert(offsetof(FlagChange, running) == 3);
static_assert(sizeof(Media) == 20 && alignof(Media) == 4);
static_assert(offsetof(Media, mask) == 4 && offsetof(Media, status) == 8);
static_assert(offsetof(Media, active) == 12 && offsetof(Media, count) == 16);
static_assert(sizeof(MediaReport) == 28 && alignof(MediaReport) == 4);
static_assert(offsetof(MediaReport, copyCount) == 20 && offsetof(MediaReport, result) == 24);

extern "C" {
Request pectin_ethernet_decode(uint64_t command) noexcept;
FlagChange pectin_ethernet_changes(bool running, bool promiscuous, uint16_t flags) noexcept;
uint32_t pectin_ethernet_mtu(uint32_t value) noexcept;
extern const int pectin_ethernet_capabilities[5];
MediaReport pectin_ethernet_media(bool up, gem::Mode link, int32_t capacity) noexcept;
}

inline Request decode(unsigned long command) noexcept { return pectin_ethernet_decode(command); }
inline FlagChange changes(bool running, bool promiscuous, uint16_t flags) noexcept {
    return pectin_ethernet_changes(running, promiscuous, flags);
}

} // namespace pectin::eth::iface
