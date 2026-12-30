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

struct Frame {
    unsigned bytes;
    bool complete, deliver;
};

struct Gather {
    unsigned count;
    bool linear, ready;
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
};

struct Secondary {
    uint32_t offset, rx, tx;
    bool enabled;
};

static_assert(sizeof(Receive) == 8 && alignof(Receive) == 4);
static_assert(offsetof(Receive, low) == 0 && offsetof(Receive, high) == 4);
static_assert(sizeof(Transmit) == 16 && alignof(Transmit) == 4);
static_assert(offsetof(Transmit, slot) == 0 && offsetof(Transmit, low) == 4);
static_assert(offsetof(Transmit, high) == 8 && offsetof(Transmit, status) == 12);
static_assert(sizeof(Frame) == 8 && alignof(Frame) == 4);
static_assert(offsetof(Frame, bytes) == 0 && offsetof(Frame, complete) == 4 && offsetof(Frame, deliver) == 5);
static_assert(sizeof(Gather) == 8 && alignof(Gather) == 4);
static_assert(offsetof(Gather, count) == 0 && offsetof(Gather, linear) == 4 && offsetof(Gather, ready) == 5);
static_assert(sizeof(Completed) == 16 && alignof(Completed) == 8);
static_assert(offsetof(Completed, packet) == 0 && offsetof(Completed, descriptors) == 8 &&
              offsetof(Completed, linear) == 12);
static_assert(sizeof(Consumer) == 40 && alignof(Consumer) == 8);
static_assert(offsetof(Consumer, context) == 0 && offsetof(Consumer, status) == 8 &&
              offsetof(Consumer, take) == 16 && offsetof(Consumer, reset) == 24 &&
              offsetof(Consumer, release) == 32);
static_assert(sizeof(Secondary) == 16 && alignof(Secondary) == 4);
static_assert(offsetof(Secondary, offset) == 0 && offsetof(Secondary, rx) == 4);
static_assert(offsetof(Secondary, tx) == 8 && offsetof(Secondary, enabled) == 12);

extern "C" {
unsigned pectin_ethernet_available(unsigned head, unsigned tail, unsigned mask) noexcept;
unsigned pectin_ethernet_advance(unsigned head, unsigned count, unsigned mask) noexcept;
uint32_t pectin_ethernet_idle(unsigned slot, unsigned mask) noexcept;
Receive pectin_ethernet_receive(uint64_t address, unsigned slot, unsigned mask) noexcept;
unsigned pectin_ethernet_publish(const Fragment *, unsigned count, unsigned head, unsigned mask,
                                 void *, void (*write)(void *, Transmit, bool) noexcept) noexcept;
unsigned pectin_ethernet_reclaim(const Consumer *, unsigned *tail, unsigned head, unsigned mask, bool *busy) noexcept;
Frame pectin_ethernet_received(uint32_t status, unsigned capacity) noexcept;
bool pectin_ethernet_valid_length(uint64_t bytes) noexcept;
Gather pectin_ethernet_gather(unsigned count, bool unmappable, unsigned available, bool busy) noexcept;
bool pectin_ethernet_restart(uint32_t pointer, uint32_t base, unsigned head, unsigned mask) noexcept;
Secondary pectin_ethernet_secondary(unsigned index, uint32_t enabled, uint64_t parked) noexcept;
}

template<class Entry, class Fence>
unsigned publish(Entry *ring, unsigned head, const Fragment *parts, unsigned count, unsigned mask, Fence &store) noexcept {
    struct Context {
        Entry *ring;
        Fence &store;
    } context{ring, store};
    const auto next = pectin_ethernet_publish(parts, count, head, mask, &context,
        [](void *ctx, Transmit words, bool first) noexcept {
            auto &port = *static_cast<Context *>(ctx);
            auto &entry = port.ring[words.slot];
            entry.low = words.low;
            entry.high = words.high;
            entry.reserved = 0;
            if (first) port.store();
            entry.status = words.status;
        });
    store();
    return next;
}

template<class Entry, class Meta, class Release>
unsigned reclaim(Entry *ring, Meta *records, unsigned &tail, unsigned head, unsigned mask,
                 bool &linear_busy, Release &release) noexcept {
    struct Context {
        Entry *ring;
        Meta *records;
        Release &release;
    } context{ring, records, release};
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
    };
    return pectin_ethernet_reclaim(&consumer, &tail, head, mask, &linear_busy);
}

struct Received {
    uint32_t status;
    Frame inspect(unsigned capacity) const noexcept { return pectin_ethernet_received(status, capacity); }
    bool complete() const noexcept { return inspect(0).complete; }
    uint32_t bytes() const noexcept { return inspect(0).bytes; }
};

enum class Operation : uint32_t { write = 1, read = 2 };

struct PhySample {
    bool responding, changed, up;
};

struct Mode {
    uint32_t mbps;
    bool full;
};

struct LinkChange {
    Mode mode;
    bool link_changed, changed;
};

struct Checksum {
    unsigned flags, sum;
};

static_assert(sizeof(PhySample) == 3 && alignof(PhySample) == 1);
static_assert(offsetof(PhySample, responding) == 0 && offsetof(PhySample, changed) == 1 && offsetof(PhySample, up) == 2);
static_assert(sizeof(Mode) == 8 && alignof(Mode) == 4 && offsetof(Mode, full) == 4);
static_assert(sizeof(LinkChange) == 12 && alignof(LinkChange) == 4);
static_assert(offsetof(LinkChange, mode) == 0 && offsetof(LinkChange, link_changed) == 8);
static_assert(offsetof(LinkChange, changed) == 9);
static_assert(sizeof(Checksum) == 8 && alignof(Checksum) == 4 && offsetof(Checksum, sum) == 4);

extern "C" {
uint32_t pectin_ethernet_maintenance(uint32_t op, uint32_t phy, uint32_t reg, uint16_t data) noexcept;
bool pectin_ethernet_mdio_valid(int32_t value) noexcept;
PhySample pectin_ethernet_phy_sample(int32_t bmsr, bool known, bool responding) noexcept;
LinkChange pectin_ethernet_link_change(int32_t aux, Mode previous, bool was_up, bool up) noexcept;
uint32_t pectin_ethernet_configuration(Mode link, bool promiscuous) noexcept;
Checksum pectin_ethernet_checksum(uint32_t status) noexcept;
}

inline uint32_t maintenance(Operation op, unsigned phy, unsigned reg, uint16_t data) noexcept {
    return pectin_ethernet_maintenance(uint32_t(op), phy, reg, data);
}
inline uint32_t configuration(Mode link, bool promiscuous) noexcept {
    return pectin_ethernet_configuration(link, promiscuous);
}
inline Checksum checksum(uint32_t status) noexcept { return pectin_ethernet_checksum(status); }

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
