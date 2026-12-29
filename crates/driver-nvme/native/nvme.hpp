#pragma once

#include "darwin_abi.hpp"
#include "identify.hpp"
#include <stddef.h>
#include <stdint.h>

namespace pectin::nvme::protocol {

constexpr uint32_t page_size = 4096;
constexpr uint32_t list_capacity = page_size / sizeof(uint64_t);
constexpr uint32_t max_bytes = page_size * list_capacity;
constexpr uint32_t admin_depth = 32, io_depth = 64;

enum Register : uint32_t { cap_low = 0, cap_high = 4, version = 8, config = 0x14, status = 0x1c };
enum class Queue { submission, completion };
enum class Identify { controller, first_namespace };
enum class Outcome : uint32_t { success, device_error, no_retry, out_of_sync, timeout };

struct Command;
extern "C" void pectin_nvme_tag(Command *, uint16_t) noexcept;

struct alignas(64) Command {
    uint32_t word[16];
    void tag(uint16_t id) noexcept { pectin_nvme_tag(this, id); }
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

struct HostMemoryEntry {
    uint64_t address;
    uint32_t pages, reserved;
};

constexpr uint32_t host_memory_entries = page_size / sizeof(HostMemoryEntry);
constexpr uint32_t host_memory_enable = 1, host_memory_return = 2;
constexpr uint64_t host_memory_default_cap = uint64_t{128} << 20;

struct HostMemoryPlan {
    uint64_t target, minimum, largest, smallest;
    uint32_t entries;
};

struct Timing {
    uint32_t stride, timeout_ms;
    static Timing decode(uint32_t low, uint32_t high) noexcept;
};

struct QueueAddresses {
    uint64_t submission, completion;
};

struct Cursor;
struct Admin;
struct Startup {
    void *context;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint32_t (*timeout_ms)(void *) noexcept;
    uint64_t (*now_us)(void *) noexcept;
    uint32_t (*status)(void *) noexcept;
    void (*delay_us)(void *, uint32_t) noexcept;
    QueueAddresses (*prepare)(void *, uint32_t, Cursor) noexcept;
    void (*publish)(void *) noexcept;
    const Admin *admin;
};

// Each successful publication reserves one physical DMA page until submit.
struct Trim {
    void *context;
    bool (*publish)(void *, const Range *, uint32_t, uint64_t *physical) noexcept;
    bool (*submit)(void *, const Command *) noexcept;
};

struct Appended {
    uint64_t first;
    uint32_t count;
    bool valid;
};

static_assert(sizeof(Command) == 64 && alignof(Command) == 64 && offsetof(Command, word) == 0);
static_assert(sizeof(Completion) == 16 && sizeof(Range) == 16 && sizeof(HostMemoryEntry) == 16);
static_assert(alignof(Range) == 8 && offsetof(Range, attributes) == 0);
static_assert(offsetof(Range, blocks) == 4 && offsetof(Range, start) == 8);
static_assert(sizeof(Extent) == 16 && alignof(Extent) == 8);
static_assert(offsetof(Extent, blockStart) == 0 && offsetof(Extent, blockCount) == 8);
static_assert(sizeof(Outcome) == 4 && alignof(Outcome) == 4);
static_assert(uint32_t(Outcome::out_of_sync) == 3 && uint32_t(Outcome::timeout) == 4);
static_assert(sizeof(HostMemoryPlan) == 40 && alignof(HostMemoryPlan) == 8);
static_assert(offsetof(HostMemoryPlan, target) == 0 && offsetof(HostMemoryPlan, minimum) == 8);
static_assert(offsetof(HostMemoryPlan, largest) == 16 && offsetof(HostMemoryPlan, smallest) == 24);
static_assert(offsetof(HostMemoryPlan, entries) == 32);
static_assert(sizeof(Timing) == 8 && alignof(Timing) == 4 && offsetof(Timing, timeout_ms) == 4);
static_assert(sizeof(QueueAddresses) == 16 && alignof(QueueAddresses) == 8 && offsetof(QueueAddresses, completion) == 8);
static_assert(sizeof(Startup) == 72 && alignof(Startup) == 8);
static_assert(offsetof(Startup, context) == 0 && offsetof(Startup, write) == 8);
static_assert(offsetof(Startup, timeout_ms) == 16 && offsetof(Startup, now_us) == 24);
static_assert(offsetof(Startup, status) == 32 && offsetof(Startup, delay_us) == 40);
static_assert(offsetof(Startup, prepare) == 48 && offsetof(Startup, publish) == 56);
static_assert(offsetof(Startup, admin) == 64);
static_assert(sizeof(Trim) == 24 && alignof(Trim) == 8);
static_assert(offsetof(Trim, context) == 0 && offsetof(Trim, publish) == 8 && offsetof(Trim, submit) == 16);
static_assert(sizeof(Appended) == 16 && alignof(Appended) == 8 && offsetof(Appended, first) == 0);
static_assert(offsetof(Appended, count) == 8 && offsetof(Appended, valid) == 12);

extern "C" {
Timing pectin_nvme_timing(uint32_t, uint32_t) noexcept;
bool pectin_nvme_fatal(uint32_t) noexcept;
uint32_t pectin_nvme_shutdown(uint32_t) noexcept;
bool pectin_nvme_shut_down(uint32_t) noexcept;
uint32_t pectin_nvme_shutdown_ms(uint32_t) noexcept;
bool pectin_nvme_start(const Startup *) noexcept;
Command pectin_nvme_identify(bool, uint64_t) noexcept;
Command pectin_nvme_health(uint64_t) noexcept;
Command pectin_nvme_transfer(bool, uint64_t, uint32_t, uint64_t, uint64_t) noexcept;
Command pectin_nvme_flush() noexcept;
Command pectin_nvme_write_cache(bool) noexcept;
Command pectin_nvme_write_cache_state() noexcept;
bool pectin_nvme_discard(uint64_t, uint64_t, uint64_t (*capacity)() noexcept, const Trim *) noexcept;
bool pectin_nvme_unmap(const Extent *, uint32_t, uint64_t, const Trim *) noexcept;
Command pectin_nvme_host_memory(uint32_t, uint32_t, uint64_t, uint32_t) noexcept;
HostMemoryPlan pectin_nvme_plan(uint32_t, uint32_t, uint32_t, uint16_t, uint64_t) noexcept;
bool pectin_nvme_usable(uint64_t, uint64_t) noexcept;
bool pectin_nvme_lost_queue(Outcome) noexcept;
bool pectin_nvme_retry(uint32_t, Outcome, bool) noexcept;
uint32_t pectin_nvme_doorbell(uint16_t, bool, uint32_t) noexcept;
bool pectin_nvme_supports_pages(uint32_t) noexcept;
Appended pectin_nvme_append(volatile uint64_t *, uint64_t, uint32_t, uint64_t, uint64_t, bool) noexcept;
bool pectin_nvme_uses_list(uint32_t) noexcept;
uint64_t pectin_nvme_second(uint32_t, uint64_t, const volatile uint64_t *) noexcept;
}

inline Timing Timing::decode(uint32_t low, uint32_t high) noexcept { return pectin_nvme_timing(low, high); }
inline bool fatal(uint32_t value) noexcept { return pectin_nvme_fatal(value); }
inline uint32_t shutdown(uint32_t value) noexcept { return pectin_nvme_shutdown(value); }
inline bool shut_down(uint32_t value) noexcept { return pectin_nvme_shut_down(value); }
inline uint32_t shutdown_ms(uint32_t us) noexcept { return pectin_nvme_shutdown_ms(us); }

inline Command identify(Identify target, uint64_t address) noexcept {
    return pectin_nvme_identify(target == Identify::first_namespace, address);
}
inline Command health(uint64_t address) noexcept { return pectin_nvme_health(address); }
inline Command transfer(bool write, uint64_t lba, uint32_t blocks, uint64_t first, uint64_t second) noexcept {
    return pectin_nvme_transfer(write, lba, blocks, first, second);
}
inline Command flush() noexcept { return pectin_nvme_flush(); }
inline Command write_cache(bool enable) noexcept { return pectin_nvme_write_cache(enable); }
inline Command write_cache_state() noexcept { return pectin_nvme_write_cache_state(); }
inline Command host_memory(uint32_t flags, uint32_t pages, uint64_t list, uint32_t entries) noexcept {
    return pectin_nvme_host_memory(flags, pages, list, entries);
}
inline HostMemoryPlan plan_host_memory(uint32_t preferred, uint32_t minimum, uint32_t descriptor_pages,
                                       uint16_t descriptors, uint64_t cap) noexcept {
    return pectin_nvme_plan(preferred, minimum, descriptor_pages, descriptors, cap);
}
inline bool host_memory_usable(uint64_t bytes, const HostMemoryPlan &plan) noexcept {
    return pectin_nvme_usable(bytes, plan.minimum);
}
inline bool lost_queue(Outcome result) noexcept { return pectin_nvme_lost_queue(result); }
inline bool retry(const Command &cmd, Outcome result, bool repeated) noexcept {
    return pectin_nvme_retry(cmd.word[0], result, repeated);
}
inline uint32_t doorbell(uint16_t id, Queue kind, uint32_t stride) noexcept {
    return pectin_nvme_doorbell(id, kind == Queue::completion, stride);
}

template<class Issue, class Fatal, class Reset>
bool run_io(const Command &cmd, Issue issue, Fatal fatal, Reset reset) noexcept {
    bool repeated = false;
    for (;;) {
        const auto result = issue(cmd);
        if (result == Outcome::success) return true;
        if ((lost_queue(result) || fatal()) && !reset()) return false;
        if (!retry(cmd, result, repeated)) return false;
        repeated = true;
    }
}

struct Consumed {
    uint16_t head;
    bool wrapped;
    Outcome outcome;
};
static_assert(sizeof(Consumed) == 8 && alignof(Consumed) == 4);
static_assert(offsetof(Consumed, head) == 0 && offsetof(Consumed, wrapped) == 2 && offsetof(Consumed, outcome) == 4);

extern "C" {
uint16_t pectin_nvme_issue(uint16_t, Command *) noexcept;
uint16_t pectin_nvme_posted(uint16_t, uint32_t) noexcept;
Consumed pectin_nvme_complete(uint16_t, uint32_t, uint16_t, bool) noexcept;
}

// Store and ring remain separate. The DMA slot belongs to the controller
// immediately after the corresponding doorbell.
struct Cursor {
    uint16_t tail, head, next;
    bool phase;

    void reset() noexcept;
    void posted(uint32_t depth) noexcept { tail = pectin_nvme_posted(tail, depth); }
    Outcome complete(uint32_t depth, uint16_t status, bool mismatched = false) noexcept {
        const auto consumed = pectin_nvme_complete(head, depth, status, mismatched);
        head = consumed.head;
        if (consumed.wrapped) phase = !phase;
        return consumed.outcome;
    }

    template<class Port>
    uint16_t issue(Port &port, uint32_t depth, Command command) noexcept {
        const auto id = next;
        next = pectin_nvme_issue(id, &command);
        port.store(tail, command);
        posted(depth);
        port.ring(Queue::submission, tail);
        return id;
    }

    template<class Port>
    bool reap(Port &port, uint32_t depth, uint16_t &id, Outcome &result) noexcept {
        const volatile Completion *entry = port.peek(head, phase);
        if (!entry) return false;
        id = entry->id;
        result = complete(depth, entry->status);
        port.ring(Queue::completion, head);
        return true;
    }
};

static_assert(sizeof(Cursor) == 8 && alignof(Cursor) == 2);
static_assert(offsetof(Cursor, tail) == 0 && offsetof(Cursor, head) == 2);
static_assert(offsetof(Cursor, next) == 4 && offsetof(Cursor, phase) == 6);
extern "C" Cursor pectin_nvme_reset() noexcept;
inline void Cursor::reset() noexcept { *this = pectin_nvme_reset(); }

struct Reply {
    uint32_t value;
    uint16_t id, status;
    bool present;
};

struct Admin {
    void *context;
    Cursor *cursor;
    uint32_t depth, stride;
    uint16_t id;
    void (*store)(void *, uint16_t, const Command *) noexcept;
    void (*ring)(void *, uint32_t, uint16_t) noexcept;
    Reply (*wait)(void *, uint16_t, bool) noexcept;
    void (*failed)(void *, bool) noexcept;
};
static_assert(sizeof(Admin) == 64 && alignof(Admin) == 8);
static_assert(offsetof(Admin, context) == 0 && offsetof(Admin, cursor) == 8);
static_assert(offsetof(Admin, depth) == 16 && offsetof(Admin, stride) == 20);
static_assert(offsetof(Admin, id) == 24 && offsetof(Admin, store) == 32);
static_assert(offsetof(Admin, ring) == 40 && offsetof(Admin, wait) == 48);
static_assert(offsetof(Admin, failed) == 56);
static_assert(sizeof(Reply) == 12 && alignof(Reply) == 4);
static_assert(offsetof(Reply, value) == 0 && offsetof(Reply, id) == 4);
static_assert(offsetof(Reply, status) == 6 && offsetof(Reply, present) == 8);

// The caller exclusively lends its submission command for in-place tagging.
extern "C" Outcome pectin_nvme_admin(const Admin *, Command *, uint32_t *) noexcept;

// The owner serializes this cursor and keeps both rings live until return.
template<class Port>
Admin admin_port(Port &port, Cursor &cursor, uint32_t depth, uint16_t id, uint32_t stride) {
    return {
        &port, &cursor, depth, stride, id,
        [](void *p, uint16_t slot, const Command *cmd) noexcept {
            static_cast<Port *>(p)->store(slot, *cmd);
        },
        [](void *p, uint32_t offset, uint16_t index) noexcept {
            static_cast<Port *>(p)->ring_at(offset, index);
        },
        [](void *p, uint16_t slot, bool phase) noexcept {
            const volatile Completion *entry = static_cast<Port *>(p)->wait(slot, phase);
            // Read once in controller order. The next doorbell can reclaim the entry.
            if (!entry) return Reply{};
            return Reply{entry->result, entry->id, entry->status, true};
        },
        [](void *p, bool lost) noexcept { static_cast<Port *>(p)->record_error(lost); },
    };
}

template<class IO, class Wait, class Prepare, class Publish>
bool start(IO &io, Wait wait, Prepare prepare, Publish publish, const Admin &admin) {
    // These callbacks and the objects they borrow live only for this synchronous startup.
    struct Context {
        IO &io;
        Wait &wait;
        Prepare &prepare;
        Publish &publish;
    } context{io, wait, prepare, publish};
    const Startup callbacks{
        &context,
        [](void *p, uint32_t offset, uint32_t value) noexcept { static_cast<Context *>(p)->io.wr32(offset, value); },
        [](void *p) noexcept { return static_cast<Context *>(p)->wait.timeout_ms(); },
        [](void *p) noexcept { return static_cast<Context *>(p)->wait.now_us(); },
        [](void *p) noexcept { return static_cast<Context *>(p)->wait.status(); },
        [](void *p, uint32_t us) noexcept { static_cast<Context *>(p)->wait.delay_us(us); },
        [](void *p, uint32_t id, Cursor initial) noexcept {
            return static_cast<Context *>(p)->prepare(id, initial);
        },
        [](void *p) noexcept { static_cast<Context *>(p)->publish(); },
        &admin,
    };
    return pectin_nvme_start(&callbacks);
}

inline bool supports_pages(uint32_t high) noexcept { return pectin_nvme_supports_pages(high); }

// The caller owns one PRP page until the native store barrier and submission.
struct Pages {
    volatile uint64_t *list;
    uint64_t first = 0;
    uint32_t count = 0;

    bool append(uint64_t address, uint64_t length, bool last) noexcept {
        const auto result = pectin_nvme_append(list, first, count, address, length, last);
        first = result.first;
        count = result.count;
        return result.valid;
    }
    bool uses_list() const noexcept { return pectin_nvme_uses_list(count); }
    uint64_t second(uint64_t list_address) const noexcept { return pectin_nvme_second(count, list_address, list); }
};

} // namespace pectin::nvme::protocol

namespace pectin::nvme {

struct ControllerFields {
    uint32_t rtd3e_us, hmpre_pages, hmmin_pages, hmminds_pages;
    uint16_t hmmaxd;
    bool supports_trim, supports_vwc;
    uint32_t max_transfer_bytes;
};
struct Namespace {
    uint64_t total_blocks;
    uint32_t sector_bytes;
};

static_assert(sizeof(ControllerFields) == 24 && alignof(ControllerFields) == 4);
static_assert(offsetof(ControllerFields, rtd3e_us) == 0 && offsetof(ControllerFields, hmpre_pages) == 4);
static_assert(offsetof(ControllerFields, hmmin_pages) == 8 && offsetof(ControllerFields, hmminds_pages) == 12);
static_assert(offsetof(ControllerFields, hmmaxd) == 16 && offsetof(ControllerFields, supports_trim) == 18);
static_assert(offsetof(ControllerFields, supports_vwc) == 19 && offsetof(ControllerFields, max_transfer_bytes) == 20);
static_assert(sizeof(Namespace) == 16 && alignof(Namespace) == 8 && offsetof(Namespace, sector_bytes) == 8);
static_assert(sizeof(SmartHealth) == 48 && alignof(SmartHealth) == 8);
static_assert(offsetof(SmartHealth, valid) == 0 && offsetof(SmartHealth, critical_warning) == 1);
static_assert(offsetof(SmartHealth, temperature_k) == 2 && offsetof(SmartHealth, avail_spare) == 4);
static_assert(offsetof(SmartHealth, avail_spare_thresh) == 5 && offsetof(SmartHealth, pct_used) == 6);
static_assert(offsetof(SmartHealth, data_units_read) == 8 && offsetof(SmartHealth, data_units_written) == 16);
static_assert(offsetof(SmartHealth, power_cycles) == 24 && offsetof(SmartHealth, power_on_hours) == 32);
static_assert(offsetof(SmartHealth, media_errors) == 40);

extern "C" {
void pectin_nvme_revision(uint32_t, char (*)[16]) noexcept;
ControllerFields pectin_nvme_controller(const volatile uint8_t *, char (*)[21], char (*)[41], char (*)[9]) noexcept;
Namespace pectin_nvme_first_namespace(const volatile uint8_t *) noexcept;
SmartHealth pectin_nvme_smart_health(const volatile uint8_t *) noexcept;
}

struct Report {
    const volatile uint8_t *bytes;

    void controller(ControllerInfo &result) const noexcept {
        const auto info = pectin_nvme_controller(bytes, &result.serial, &result.model, &result.firmware);
        result.rtd3e_us = info.rtd3e_us;
        result.hmpre_pages = info.hmpre_pages;
        result.hmmin_pages = info.hmmin_pages;
        result.hmminds_pages = info.hmminds_pages;
        result.hmmaxd = info.hmmaxd;
        result.supports_trim = info.supports_trim;
        result.supports_vwc = info.supports_vwc;
        result.max_transfer_bytes = info.max_transfer_bytes;
    }

    bool first_namespace(ControllerInfo &result) const noexcept {
        const auto ns = pectin_nvme_first_namespace(bytes);
        result.total_blocks = ns.total_blocks;
        if (!ns.sector_bytes) return false;
        result.sector_bytes = ns.sector_bytes;
        return true;
    }

    SmartHealth health() const noexcept { return pectin_nvme_smart_health(bytes); }
};

namespace smart {

constexpr uint32_t client_type = 12;
constexpr uint32_t health_size = 512;
constexpr uint32_t identify_size = 4096;

enum class Read : uint32_t { health, warning, controller, first_namespace, bad_argument, unsupported };
struct Request {
    uint64_t destination;
    uint32_t size;
    Read read;
};
static_assert(sizeof(Request) == 16 && alignof(Request) == 8);
static_assert(offsetof(Request, destination) == 0 && offsetof(Request, size) == 8 && offsetof(Request, read) == 12);

extern "C" Request pectin_nvme_decode(uint32_t, uint32_t, const uint64_t *, uint32_t, const void *,
                                     uint32_t, bool) noexcept;
extern "C" bool pectin_nvme_sample_due(uint64_t, uint64_t *) noexcept;

inline IOReturn decode(uint32_t selector, const IOExternalMethodArguments &a, Request &out) noexcept {
    if (a.asyncWakePort || a.structureInputDescriptor || a.structureOutputDescriptor ||
        a.structureOutputSize) return kIOReturnBadArgument;
    const auto request = pectin_nvme_decode(selector, a.scalarInputCount, a.scalarInput, a.structureInputSize,
                                           a.structureInput, a.scalarOutputCount, a.scalarOutput != nullptr);
    if (request.read == Read::bad_argument) return kIOReturnBadArgument;
    if (request.read == Read::unsupported) return kIOReturnUnsupported;
    out = request;
    // Only the native copyout may use the user-space destination.
    return out.read == Read::warning || out.destination ? kIOReturnSuccess : kIOReturnBadArgument;
}

template<unsigned N>
inline void snapshot(uint8_t (&output)[N], Report dma) noexcept {
    for (unsigned i = 0; i < N; ++i) output[i] = dma.bytes[i];
}

struct HealthLog {
    uint8_t bytes[health_size];
    uint64_t next_us;
    bool available;

    template<class Fetch>
    bool sample(uint64_t now, SmartHealth &summary, Fetch fetch) noexcept {
        if (!pectin_nvme_sample_due(now, &next_us)) return available;
        const auto *page = fetch();
        available = page != nullptr;
        if (available) {
            snapshot(bytes, Report{page});
            summary = Report{bytes}.health();
        }
        return available;
    }
};

} // namespace smart
} // namespace pectin::nvme
