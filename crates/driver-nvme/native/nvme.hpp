#pragma once

#include "darwin_abi.hpp"
#include "identify.hpp"
#include "../../driver-storage/native/storage.hpp"
#include "../../kernel-iokit/native/dma.hpp"
#include <stddef.h>
#include <stdint.h>

namespace pectin::nvme::protocol {

constexpr uint32_t page_size = 4096;
constexpr uint32_t list_capacity = page_size / sizeof(uint64_t);
constexpr uint32_t max_bytes = page_size * list_capacity;
constexpr uint32_t admin_depth = 32, io_depth = 64;

enum Register : uint32_t { cap_low = 0, cap_high = 4, version = 8, config = 0x14, status = 0x1c };
enum class CacheRequest : uint32_t { enable = 3, disable = 4, read = 5 };
static_assert(sizeof(CacheRequest) == 4 && alignof(CacheRequest) == 4);
static_assert(uint32_t(CacheRequest::enable) == 3);
static_assert(uint32_t(CacheRequest::disable) == 4 && uint32_t(CacheRequest::read) == 5);
enum class Outcome : uint32_t { success, device_error, no_retry, out_of_sync, timeout };

struct alignas(64) Command {
    uint32_t word[16];
};

struct alignas(16) Completion {
    uint32_t result, reserved;
    uint16_t submission_head, queue, id, status;
};

struct Range {
    uint32_t attributes, blocks;
    uint64_t start;
};

struct Extent {
    uint64_t blockStart, blockCount;
};

constexpr uint64_t host_memory_default_cap = uint64_t{128} << 20;

struct Timing {
    uint32_t stride, timeout_ms;
    bool supports_pages;
    static Timing decode(uint32_t low, uint32_t high) noexcept;
};

struct QueueAddresses {
    uint64_t submission, completion;
};

struct Cursor;
struct Reply {
    uint32_t value;
    uint16_t id, status;
    bool present;
};

struct Clock {
    uint64_t (*uptime)() noexcept;
    uint64_t (*ticks)(uint64_t ns) noexcept;
};
static_assert(sizeof(Clock) == 16 && alignof(Clock) == 8);
static_assert(offsetof(Clock, uptime) == 0 && offsetof(Clock, ticks) == 8);

struct Admin {
    void *context;
    Cursor *cursor;
    uint32_t depth, stride;
    uint16_t id;
    void (*store)(void *, uint16_t, const Command *) noexcept;
    void (*ring)(void *, uint32_t, uint16_t) noexcept;
    Reply (*wait)(void *, uint16_t, bool, uint64_t) noexcept;
    void (*failed)(void *, bool) noexcept;
    Clock clock;
    uint64_t timeout_us;
};
static_assert(sizeof(Admin) == 88 && alignof(Admin) == 8);
static_assert(offsetof(Admin, context) == 0 && offsetof(Admin, cursor) == 8);
static_assert(offsetof(Admin, depth) == 16 && offsetof(Admin, stride) == 20);
static_assert(offsetof(Admin, id) == 24 && offsetof(Admin, store) == 32);
static_assert(offsetof(Admin, ring) == 40 && offsetof(Admin, wait) == 48);
static_assert(offsetof(Admin, failed) == 56 && offsetof(Admin, clock) == 64);
static_assert(offsetof(Admin, timeout_us) == 80);
static_assert(sizeof(Reply) == 12 && alignof(Reply) == 4);
static_assert(offsetof(Reply, value) == 0 && offsetof(Reply, id) == 4);
static_assert(offsetof(Reply, status) == 6 && offsetof(Reply, present) == 8);

struct Startup {
    void *context;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint32_t (*timeout_ms)(void *) noexcept;
    uint64_t (*now_us)(void *) noexcept;
    uint32_t (*status)(void *) noexcept;
    void (*delay_us)(void *, uint32_t) noexcept;
    QueueAddresses (*prepare)(void *, uint32_t, Cursor) noexcept;
    void (*publish)(void *) noexcept;
    Admin admin;
};

// A publication reserves one DMA page on its owner until release.
struct Operations;
struct Trim {
    const Operations *operations;
    bool (*publish)(const Range *, uint32_t, uint64_t *physical, void **owner) noexcept;
    void (*release)(void *, bool) noexcept;
};

static_assert(sizeof(Command) == 64 && alignof(Command) == 64 && offsetof(Command, word) == 0);
static_assert(sizeof(Completion) == 16 && sizeof(Range) == 16);
static_assert(alignof(Range) == 8 && offsetof(Range, attributes) == 0);
static_assert(offsetof(Range, blocks) == 4 && offsetof(Range, start) == 8);
static_assert(sizeof(Extent) == 16 && alignof(Extent) == 8);
static_assert(offsetof(Extent, blockStart) == 0 && offsetof(Extent, blockCount) == 8);
static_assert(sizeof(Outcome) == 4 && alignof(Outcome) == 4);
static_assert(uint32_t(Outcome::out_of_sync) == 3 && uint32_t(Outcome::timeout) == 4);
static_assert(sizeof(Timing) == 12 && alignof(Timing) == 4);
static_assert(offsetof(Timing, timeout_ms) == 4 && offsetof(Timing, supports_pages) == 8);
static_assert(sizeof(QueueAddresses) == 16 && alignof(QueueAddresses) == 8 && offsetof(QueueAddresses, completion) == 8);
static_assert(sizeof(Startup) == 152 && alignof(Startup) == 8);
static_assert(offsetof(Startup, context) == 0 && offsetof(Startup, write) == 8);
static_assert(offsetof(Startup, timeout_ms) == 16 && offsetof(Startup, now_us) == 24);
static_assert(offsetof(Startup, status) == 32 && offsetof(Startup, delay_us) == 40);
static_assert(offsetof(Startup, prepare) == 48 && offsetof(Startup, publish) == 56);
static_assert(offsetof(Startup, admin) == 64);
static_assert(sizeof(Trim) == 24 && alignof(Trim) == 8);
static_assert(offsetof(Trim, operations) == 0 && offsetof(Trim, publish) == 8 && offsetof(Trim, release) == 16);

extern "C" {
Timing pectin_nvme_timing(uint32_t, uint32_t) noexcept;
bool pectin_nvme_stop(const Startup *, uint32_t, uint32_t) noexcept;
bool pectin_nvme_start(const Startup *) noexcept;
bool pectin_nvme_discard(uint64_t, uint64_t, uint64_t (*capacity)() noexcept, const Trim *) noexcept;
bool pectin_nvme_unmap(const Extent *, uint32_t, uint64_t, const Trim *) noexcept;
}

inline Timing Timing::decode(uint32_t low, uint32_t high) noexcept { return pectin_nvme_timing(low, high); }

enum class Offer : uint32_t { disabled, no_list, unavailable, enabled };

// The controller retains the list page and up to 256 device-only chunks.
// Release the buffer only before publication or after the controller returns it.
struct HostBuffer {
    platform::UncachedDmaRegion list;
    platform::DeviceDmaRegion chunks[256];
    uint32_t count;
    uint64_t bytes;
    bool enabled;
};
static_assert(sizeof(HostBuffer) == 6200 && alignof(HostBuffer) == 8);
static_assert(offsetof(HostBuffer, list) == 0 && offsetof(HostBuffer, chunks) == 32);
static_assert(offsetof(HostBuffer, count) == 6176 && offsetof(HostBuffer, bytes) == 6184);
static_assert(offsetof(HostBuffer, enabled) == 6192);

struct Memory {
    HostBuffer *buffer;
    const platform::StorageOps *ops;
    decltype(&cpu_cache_clean_inv) clean;
    void (*publish)() noexcept;
    const Admin *admin;
};
static_assert(sizeof(Memory) == 40 && alignof(Memory) == 8);
static_assert(offsetof(Memory, buffer) == 0 && offsetof(Memory, ops) == 8);
static_assert(offsetof(Memory, clean) == 16 && offsetof(Memory, publish) == 24);
static_assert(offsetof(Memory, admin) == 32);
static_assert(sizeof(Offer) == 4 && alignof(Offer) == 4);

extern "C" Offer pectin_nvme_offer(Memory *, uint32_t, uint32_t, uint32_t, uint16_t,
                                   uint64_t, uint64_t *) noexcept;
extern "C" void pectin_nvme_release_hmb(HostBuffer *, const platform::StorageOps *) noexcept;

struct Consumed {
    uint16_t head;
    bool wrapped;
    Outcome outcome;
};
static_assert(sizeof(Consumed) == 8 && alignof(Consumed) == 4);
static_assert(offsetof(Consumed, head) == 0 && offsetof(Consumed, wrapped) == 2 && offsetof(Consumed, outcome) == 4);

struct Submission {
    uint32_t depth, stride;
    uint16_t id, generation, tail;
    bool interrupts, online;
};

struct Drain;
struct Recovery;

// A non-null recovery keeps the I/O lock until finish returns a slot or failure.
struct Claim {
    int32_t slot;
    const Recovery *recovery;
};

struct HostMemory {
    uint64_t physical;
    uint32_t pages, entries;
};

struct Recovery {
    Startup (*restart)(void *) noexcept;
    HostMemory (*online)(void *) noexcept;
    Claim (*finish)(void *, bool returned, bool success) noexcept;
};

enum class WaitPhase : uint8_t { Initial, Retry, Resume };

// A non-null drain lends the waiting thread the IRQ lock until wait resumes.
// Pending without a drain means the waiter has dropped the lock and woken.
struct Wait {
    Outcome outcome;
    uint32_t depth, stride;
    uint16_t id;
    bool interrupts, pending;
    const Drain *drain;
};

static_assert(sizeof(Claim) == 16 && alignof(Claim) == 8);
static_assert(offsetof(Claim, slot) == 0 && offsetof(Claim, recovery) == 8);
static_assert(sizeof(HostMemory) == 16 && alignof(HostMemory) == 8);
static_assert(offsetof(HostMemory, physical) == 0 && offsetof(HostMemory, pages) == 8);
static_assert(offsetof(HostMemory, entries) == 12);
static_assert(sizeof(Recovery) == 24 && alignof(Recovery) == 8);
static_assert(offsetof(Recovery, restart) == 0 && offsetof(Recovery, online) == 8);
static_assert(offsetof(Recovery, finish) == 16);
static_assert(sizeof(Wait) == 24 && alignof(Wait) == 8);
static_assert(offsetof(Wait, outcome) == 0 && offsetof(Wait, depth) == 4);
static_assert(offsetof(Wait, stride) == 8 && offsetof(Wait, id) == 12);
static_assert(offsetof(Wait, interrupts) == 14 && offsetof(Wait, pending) == 15);
static_assert(offsetof(Wait, drain) == 16);

struct Operations {
    Claim (*claim)(void *, bool wait) noexcept;
    Submission (*begin)(void *) noexcept;
    void (*store)(void *, uint32_t, uint16_t, uint16_t, const Command *) noexcept;
    void (*ring)(void *, uint32_t, bool) noexcept;
    Clock clock;
    Wait (*wait)(void *, uint32_t, uint64_t, WaitPhase phase, bool interrupts) noexcept;
    uint32_t (*lock_error)(void *, bool) noexcept;
    void (*release)(void *, uint32_t, bool, bool) noexcept;
    void (*record)(void *, bool) noexcept;
};

struct IoQueue {
    void *context;
    const Operations *operations;
};

static_assert(sizeof(Submission) == 16 && alignof(Submission) == 4);
static_assert(offsetof(Submission, depth) == 0 && offsetof(Submission, stride) == 4);
static_assert(offsetof(Submission, id) == 8 && offsetof(Submission, generation) == 10);
static_assert(offsetof(Submission, tail) == 12 && offsetof(Submission, interrupts) == 14);
static_assert(offsetof(Submission, online) == 15);
static_assert(sizeof(Operations) == 80 && alignof(Operations) == 8);
static_assert(offsetof(Operations, claim) == 0 && offsetof(Operations, begin) == 8);
static_assert(offsetof(Operations, store) == 16 && offsetof(Operations, ring) == 24);
static_assert(offsetof(Operations, clock) == 32 && offsetof(Operations, wait) == 48);
static_assert(offsetof(Operations, lock_error) == 56 && offsetof(Operations, release) == 64);
static_assert(offsetof(Operations, record) == 72);
static_assert(sizeof(IoQueue) == 16 && alignof(IoQueue) == 8);
static_assert(offsetof(IoQueue, context) == 0 && offsetof(IoQueue, operations) == 8);

extern "C" bool pectin_nvme_synchronize(IoQueue) noexcept;

struct MediaController {
    void *context;
    const ControllerInfo *info;
    bool online;
};
struct MediaSource {
    MediaController (*current)() noexcept;
    const Operations *operations;
};

static_assert(sizeof(MediaController) == 24 && alignof(MediaController) == 8);
static_assert(offsetof(MediaController, context) == 0 && offsetof(MediaController, info) == 8);
static_assert(offsetof(MediaController, online) == 16);
static_assert(sizeof(MediaSource) == 16 && alignof(MediaSource) == 8);
static_assert(offsetof(MediaSource, current) == 0 && offsetof(MediaSource, operations) == 8);

extern "C" void pectin_nvme_install_media(uint64_t *methods, const MediaSource *source) noexcept;

using Copy = bool (*)(const void *, uint64_t, uint64_t) noexcept;

struct Buffer {
    void *descriptor;
    const void *mapping;
    volatile uint64_t *list;
    uint64_t physical, total;
    uint32_t sector, limit;
    void (*sync)(const void *, uint64_t, uint64_t) noexcept;
    void (*barrier)() noexcept;
    const void *context;
    Copy copy;
};

static_assert(sizeof(Buffer) == 80 && alignof(Buffer) == 8);
static_assert(offsetof(Buffer, descriptor) == 0 && offsetof(Buffer, mapping) == 8);
static_assert(offsetof(Buffer, list) == 16 && offsetof(Buffer, physical) == 24);
static_assert(offsetof(Buffer, total) == 32 && offsetof(Buffer, sector) == 40);
static_assert(offsetof(Buffer, limit) == 44);
static_assert(offsetof(Buffer, sync) == 48 && offsetof(Buffer, barrier) == 56);
static_assert(offsetof(Buffer, context) == 64 && offsetof(Buffer, copy) == 72);

extern "C" storage::Progress pectin_nvme_request(IoQueue, const Buffer *, uint64_t, uint64_t, uint32_t, bool) noexcept;
extern "C" bool pectin_nvme_raw(IoQueue, uint64_t, uint32_t, uint32_t, uint32_t, bool, uint64_t, void *,
                                void (*)(void *, uint64_t, uint64_t) noexcept) noexcept;

struct Entry {
    uint16_t head, id, status;
    bool present;
};

struct Drain {
    Entry (*peek)(void *) noexcept;
    void (*finish)(void *, uint32_t, uint16_t, Consumed) noexcept;
    void (*acknowledge)(void *, uint32_t) noexcept;
};

static_assert(sizeof(Entry) == 8 && alignof(Entry) == 2);
static_assert(offsetof(Entry, head) == 0 && offsetof(Entry, id) == 2);
static_assert(offsetof(Entry, status) == 4 && offsetof(Entry, present) == 6);
static_assert(sizeof(Drain) == 24 && alignof(Drain) == 8);
static_assert(offsetof(Drain, peek) == 0);
static_assert(offsetof(Drain, finish) == 8 && offsetof(Drain, acknowledge) == 16);
extern "C" void pectin_nvme_reap(void *, const Drain *, uint32_t, uint16_t, uint32_t) noexcept;

struct Cursor {
    uint16_t tail, head, next;
    bool phase;

    void reset() noexcept;
};

static_assert(sizeof(Cursor) == 8 && alignof(Cursor) == 2);
static_assert(offsetof(Cursor, tail) == 0 && offsetof(Cursor, head) == 2);
static_assert(offsetof(Cursor, next) == 4 && offsetof(Cursor, phase) == 6);
extern "C" Cursor pectin_nvme_reset() noexcept;
inline void Cursor::reset() noexcept { *this = pectin_nvme_reset(); }

struct PollState {
    uint64_t offset, lba, remaining, done;
    uint32_t chunk;
    uint16_t id, op;
};

enum class Admission : uint32_t { accepted, invalid, unsupported };

struct PollPort {
    void *context;
    uint32_t depth, stride;
    uint16_t id;
    uint16_t (*next)(void *) noexcept;
    uint16_t (*store)(void *, uint16_t, const Command *) noexcept;
    void (*submit)(void *, uint32_t, uint16_t) noexcept;
    Entry (*peek)(void *) noexcept;
    void (*acknowledge)(void *, uint32_t, Consumed) noexcept;
};

struct PollResult {
    Outcome outcome;
    bool complete;
};

static_assert(sizeof(PollState) == 40 && alignof(PollState) == 8);
static_assert(offsetof(PollState, offset) == 0 && offsetof(PollState, lba) == 8);
static_assert(offsetof(PollState, remaining) == 16 && offsetof(PollState, done) == 24);
static_assert(offsetof(PollState, chunk) == 32 && offsetof(PollState, id) == 36 && offsetof(PollState, op) == 38);
static_assert(sizeof(Admission) == 4 && alignof(Admission) == 4);
static_assert(sizeof(PollPort) == 64 && alignof(PollPort) == 8);
static_assert(offsetof(PollPort, context) == 0 && offsetof(PollPort, depth) == 8);
static_assert(offsetof(PollPort, stride) == 12 && offsetof(PollPort, id) == 16);
static_assert(offsetof(PollPort, next) == 24 && offsetof(PollPort, store) == 32);
static_assert(offsetof(PollPort, submit) == 40 && offsetof(PollPort, peek) == 48);
static_assert(offsetof(PollPort, acknowledge) == 56);
static_assert(sizeof(PollResult) == 8 && alignof(PollResult) == 4);
static_assert(offsetof(PollResult, outcome) == 0 && offsetof(PollResult, complete) == 4);

extern "C" Admission pectin_nvme_polled_request(PollState *, uint32_t, uint32_t, uint64_t, uint64_t,
                                               uint64_t, uint64_t, uint32_t) noexcept;
extern "C" PollResult pectin_nvme_poll(const PollPort *, const Buffer *, PollState *, bool) noexcept;

// Read each cursor field at the point of use. The poller can take over a
// live queue with interrupts disabled and cannot wait for the IRQ lock.
template<class Port>
PollResult poll(Port &port, Cursor &cursor, uint32_t depth, uint16_t id, uint32_t stride,
                const Buffer &buffer, PollState &state, bool start) noexcept {
    struct Context {
        Port &port;
        Cursor &cursor;
    } context{port, cursor};
    const PollPort callbacks{
        &context, depth, stride, id,
        [](void *p) noexcept { return static_cast<Context *>(p)->cursor.next; },
        [](void *p, uint16_t next, const Command *cmd) noexcept {
            auto &c = *static_cast<Context *>(p);
            c.cursor.next = next;
            c.port.store(c.cursor.tail, *cmd);
            return c.cursor.tail;
        },
        [](void *p, uint32_t offset, uint16_t tail) noexcept {
            auto &c = *static_cast<Context *>(p);
            c.cursor.tail = tail;
            c.port.ring_at(offset, tail);
        },
        [](void *p) noexcept {
            auto &c = *static_cast<Context *>(p);
            const volatile Completion *entry = c.port.peek(c.cursor.head, c.cursor.phase);
            if (!entry) return Entry{};
            const uint16_t id = entry->id;
            const uint16_t status = entry->status;
            return Entry{c.cursor.head, id, status, true};
        },
        [](void *p, uint32_t offset, Consumed consumed) noexcept {
            auto &c = *static_cast<Context *>(p);
            c.cursor.head = consumed.head;
            if (consumed.wrapped) c.cursor.phase = !c.cursor.phase;
            c.port.ring_at(offset, c.cursor.head);
        },
    };
    return pectin_nvme_poll(&callbacks, &buffer, &state, start);
}

// The owner lends the scratch DMA page for Identify and SMART requests.
extern "C" Outcome pectin_nvme_admin(const Admin *, CacheRequest, uint32_t *) noexcept;

// The owner serializes this cursor and keeps both rings live until return.
template<auto port>
Admin admin_port(void *context, Cursor &cursor, uint32_t depth, uint16_t id, uint32_t stride, Clock clock) {
    return {
        context, &cursor, depth, stride, id,
        [](void *p, uint16_t slot, const Command *cmd) noexcept {
            port(p).store(slot, *cmd);
        },
        [](void *p, uint32_t offset, uint16_t index) noexcept {
            port(p).ring_at(offset, index);
        },
        [](void *p, uint16_t slot, bool phase, uint64_t deadline) noexcept {
            const volatile Completion *entry = port(p).wait(slot, phase, deadline);
            // Read once in controller order. The next doorbell can reclaim the entry.
            if (!entry) return Reply{};
            return Reply{entry->result, entry->id, entry->status, true};
        },
        [](void *p, bool lost) noexcept { port(p).record_error(lost); },
        clock, port(context).timeout,
    };
}

template<class Port>
Admin admin_port(Port &port, Cursor &cursor, uint32_t depth, uint16_t id, uint32_t stride, Clock clock) {
    return admin_port<[](void *p) -> Port & { return *static_cast<Port *>(p); }>(
        &port, cursor, depth, id, stride, clock);
}

} // namespace pectin::nvme::protocol

namespace pectin::nvme {

static_assert(sizeof(ControllerInfo) == 192 && alignof(ControllerInfo) == 8);
static_assert(offsetof(ControllerInfo, online) == 0 && offsetof(ControllerInfo, pcie_gen) == 1);
static_assert(offsetof(ControllerInfo, pcie_width) == 2 && offsetof(ControllerInfo, revision_id) == 3);
static_assert(offsetof(ControllerInfo, vendor_id) == 4 && offsetof(ControllerInfo, device_id) == 6);
static_assert(offsetof(ControllerInfo, subsys_vendor_id) == 8 && offsetof(ControllerInfo, subsys_id) == 10);
static_assert(offsetof(ControllerInfo, link_status) == 12 && offsetof(ControllerInfo, nvme_version) == 16);
static_assert(offsetof(ControllerInfo, sector_bytes) == 20 && offsetof(ControllerInfo, total_blocks) == 24);
static_assert(offsetof(ControllerInfo, max_transfer_bytes) == 32);
static_assert(offsetof(ControllerInfo, hmpre_pages) == 36 && offsetof(ControllerInfo, hmmin_pages) == 40);
static_assert(offsetof(ControllerInfo, hmminds_pages) == 44 && offsetof(ControllerInfo, hmmaxd) == 48);
static_assert(offsetof(ControllerInfo, hmb_bytes) == 56 && offsetof(ControllerInfo, rtd3e_us) == 64);
static_assert(offsetof(ControllerInfo, supports_trim) == 68 && offsetof(ControllerInfo, supports_vwc) == 69);
static_assert(offsetof(ControllerInfo, model) == 70 && offsetof(ControllerInfo, serial) == 111);
static_assert(offsetof(ControllerInfo, firmware) == 132 && offsetof(ControllerInfo, smart) == 144);
static_assert(sizeof(SmartHealth) == 48 && alignof(SmartHealth) == 8);
static_assert(offsetof(SmartHealth, valid) == 0 && offsetof(SmartHealth, critical_warning) == 1);
static_assert(offsetof(SmartHealth, temperature_k) == 2 && offsetof(SmartHealth, avail_spare) == 4);
static_assert(offsetof(SmartHealth, avail_spare_thresh) == 5 && offsetof(SmartHealth, pct_used) == 6);
static_assert(offsetof(SmartHealth, data_units_read) == 8 && offsetof(SmartHealth, data_units_written) == 16);
static_assert(offsetof(SmartHealth, power_cycles) == 24 && offsetof(SmartHealth, power_on_hours) == 32);
static_assert(offsetof(SmartHealth, media_errors) == 40);

extern "C" void pectin_nvme_revision(uint32_t, char (*)[16]) noexcept;
extern "C" bool pectin_nvme_identify(const protocol::Admin *, uint64_t, const volatile uint8_t *,
                                     ControllerInfo *, uint8_t (*)[4096], uint8_t (*)[4096]) noexcept;

namespace smart {

constexpr uint32_t client_type = 12;
constexpr uint32_t health_size = 512;
constexpr uint32_t identify_size = 4096;

enum class Read : uint32_t { health, warning, controller, first_namespace };
struct Request {
    uint64_t destination;
    uint32_t size;
    Read read;
};
static_assert(sizeof(Request) == 16 && alignof(Request) == 8);
static_assert(offsetof(Request, destination) == 0 && offsetof(Request, size) == 8 && offsetof(Request, read) == 12);

static_assert(uint32_t(Read::health) == 0 && uint32_t(Read::warning) == 1);
static_assert(uint32_t(Read::controller) == 2 && uint32_t(Read::first_namespace) == 3);
static_assert(kIOReturnSuccess == 0 && uint32_t(kIOReturnBadArgument) == 0xe00002c2);
static_assert(uint32_t(kIOReturnUnsupported) == 0xe00002c7);
static_assert(sizeof(IOExternalMethodArguments) == 120 && alignof(IOExternalMethodArguments) == 8);
static_assert(offsetof(IOExternalMethodArguments, asyncWakePort) == 8);
static_assert(offsetof(IOExternalMethodArguments, scalarInput) == 32);
static_assert(offsetof(IOExternalMethodArguments, scalarInputCount) == 40);
static_assert(offsetof(IOExternalMethodArguments, structureInput) == 48);
static_assert(offsetof(IOExternalMethodArguments, structureInputSize) == 56);
static_assert(offsetof(IOExternalMethodArguments, structureInputDescriptor) == 64);
static_assert(offsetof(IOExternalMethodArguments, scalarOutput) == 72);
static_assert(offsetof(IOExternalMethodArguments, scalarOutputCount) == 80);
static_assert(offsetof(IOExternalMethodArguments, structureOutputSize) == 96);
static_assert(offsetof(IOExternalMethodArguments, structureOutputDescriptor) == 104);

extern "C" IOReturn pectin_nvme_decode(uint32_t, const IOExternalMethodArguments *, Request *) noexcept;

struct HealthLog {
    uint8_t bytes[health_size];
    uint64_t next_us;
    bool available;
};
static_assert(sizeof(HealthLog) == 528 && alignof(HealthLog) == 8);
static_assert(offsetof(HealthLog, bytes) == 0 && offsetof(HealthLog, next_us) == 512);
static_assert(offsetof(HealthLog, available) == 520);

enum class Sample : uint32_t { unavailable = 0, cached = 1, refreshed = 2 };
extern "C" Sample pectin_nvme_sample(const protocol::Admin *, uint64_t, const volatile uint8_t *,
                                     void (*)() noexcept, uint64_t, HealthLog *, SmartHealth *) noexcept;

} // namespace smart
} // namespace pectin::nvme
