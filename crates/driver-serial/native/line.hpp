#pragma once

#include "stream.hpp"
#include <stddef.h>

namespace pectin::serial {

struct Line {
    uint32_t rate, bits, parity, stops;
    bool sendBreak;
};

struct Queue {
    static constexpr unsigned capacity = 4096;
    uint32_t first, count;
    uint16_t bytes[capacity];
};

// Same field order as the original Port members from flow through awaitingTx.
struct Flow {
    uint32_t flags;
    bool wired, paused, throttled;
    uint8_t xon, xoff, urgent;
    bool controlPending, awaitingTx;
};

struct Registers {
    const void *context;
    uint32_t (*read)(const void *, uint32_t) noexcept;
    void (*write)(const void *, uint32_t, uint32_t) noexcept;
};

struct PortView {
    Line *line;
    Queue *tx, *rx;
    uint32_t *flags;
    Flow *flow;
};

struct Locked {
    PortView port;
    Registers io;
};

enum class Status : uint8_t { success, notOpen, unsupported, badArgument, busy, wait };
struct Observation {
    uint64_t drainNs;
    uint32_t flags;
    Status status;
};
struct Reply {
    uint32_t value;
    bool supported;
};
struct Transfer {
    uint32_t count;
    Status status;
};
struct Event {
    uint32_t code, value;
    Status status;
};

// Lend initialized, disjoint fields for one synchronous operation under
// the port's simple lock. No view is retained across waits or wakeups.
extern "C" {
void pectin_serial_pump(Locked *, bool txInterrupt) noexcept;
void pectin_serial_acquire(Locked *) noexcept;
void pectin_serial_stop(Locked *) noexcept;
Status pectin_serial_set(Locked *, uint32_t value, uint32_t mask) noexcept;
Observation pectin_serial_observe(const Locked *, uint32_t desired, uint32_t mask) noexcept;
Status pectin_serial_execute(Locked *, uint32_t event, uint32_t value) noexcept;
Reply pectin_serial_request(const Locked *, uint32_t event) noexcept;
Reply pectin_serial_delay(uint32_t event, uint32_t value, bool sleep) noexcept;
Transfer pectin_serial_send(Locked *, const uint8_t *, uint32_t size) noexcept;
Transfer pectin_serial_read(Locked *, uint8_t *, uint32_t size, uint32_t minimum) noexcept;
uint32_t pectin_serial_next(const Queue *) noexcept;
Event pectin_serial_dequeue(Locked *, bool sleep) noexcept;
}

static_assert(sizeof(Line) == 20 && alignof(Line) == 4);
static_assert(offsetof(Line, rate) == 0 && offsetof(Line, bits) == 4);
static_assert(offsetof(Line, parity) == 8 && offsetof(Line, stops) == 12 && offsetof(Line, sendBreak) == 16);
static_assert(kPdEValidDataByte == 85 && kPdRs232ELineBreak == 249);
static_assert(pd_op(26) == 104 && pd_op(24) == 96 && pd_op(23) == 92);
static_assert(kPdSTxqEmpty == 0x04000000 && kPdSTxqLowWater == 0x02000000);
static_assert(kPdSTxqHighWater == 0x01000000 && kPdSTxqFull == 0x00800000);
static_assert(Queue::capacity == 4096 && kPdSTxEnable == 0x20000000 && kPdSRxEnable == 0x00400000);
static_assert(kPdSAcquired == 0x80000000 && kPdSActive == 0x40000000 && kPdSTxBusy == 0x10000000);
static_assert(kPdSTxEvent == 0x08000000 && kPdSRxEvent == 0x00100000 && kPdRs232SRts == 4 && kPdRs232SCts == 32);
static_assert(kPdEEoq == 0 && kPdEActive == 5 && kPdETxqSize == 11 && kPdERxqSize == 15);
static_assert(kPdETxqAvailable == 35 && kPdERxqAvailable == 39 && kPdETxqFlush == 40 && kPdERxqFlush == 47);
static_assert(kPdEDataRate == 51 && kPdERxDataRate == 55 && kPdEDataSize == 59 && kPdERxDataSize == 63);
static_assert(kPdEDataIntegrity == 67 && kPdERxDataIntegrity == 71 && kPdEDelay == 75 && kPdEFlowControl == 83);
static_assert(kPdRs232EXoffByte == 233 && kPdRs232EXonByte == 237);
static_assert(kPdRs232EStopBits == 243 && kPdRs232ERxStopBits == 247);

static_assert(sizeof(Queue) == 8200 && alignof(Queue) == 4);
static_assert(offsetof(Queue, first) == 0 && offsetof(Queue, count) == 4 && offsetof(Queue, bytes) == 8);
static_assert(sizeof(Flow) == 12 && alignof(Flow) == 4);
static_assert(offsetof(Flow, flags) == 0 && offsetof(Flow, wired) == 4 && offsetof(Flow, paused) == 5);
static_assert(offsetof(Flow, throttled) == 6 && offsetof(Flow, xon) == 7 && offsetof(Flow, xoff) == 8);
static_assert(offsetof(Flow, urgent) == 9 && offsetof(Flow, controlPending) == 10 && offsetof(Flow, awaitingTx) == 11);
static_assert(sizeof(Registers) == 24 && alignof(Registers) == 8);
static_assert(offsetof(Registers, context) == 0 && offsetof(Registers, read) == 8 && offsetof(Registers, write) == 16);
static_assert(sizeof(PortView) == 40 && alignof(PortView) == 8);
static_assert(offsetof(PortView, line) == 0 && offsetof(PortView, tx) == 8 && offsetof(PortView, rx) == 16);
static_assert(offsetof(PortView, flags) == 24 && offsetof(PortView, flow) == 32);
static_assert(sizeof(Locked) == 64 && alignof(Locked) == 8);
static_assert(offsetof(Locked, port) == 0 && offsetof(Locked, io) == 40);
static_assert(sizeof(Status) == 1 && alignof(Status) == 1);
static_assert(uint8_t(Status::success) == 0 && uint8_t(Status::notOpen) == 1 && uint8_t(Status::unsupported) == 2);
static_assert(uint8_t(Status::badArgument) == 3 && uint8_t(Status::busy) == 4 && uint8_t(Status::wait) == 5);
static_assert(sizeof(Observation) == 16 && alignof(Observation) == 8);
static_assert(offsetof(Observation, drainNs) == 0 && offsetof(Observation, flags) == 8 && offsetof(Observation, status) == 12);
static_assert(sizeof(Reply) == 8 && alignof(Reply) == 4 && offsetof(Reply, value) == 0 && offsetof(Reply, supported) == 4);
static_assert(sizeof(Transfer) == 8 && alignof(Transfer) == 4);
static_assert(offsetof(Transfer, count) == 0 && offsetof(Transfer, status) == 4);
static_assert(sizeof(Event) == 12 && alignof(Event) == 4);
static_assert(offsetof(Event, code) == 0 && offsetof(Event, value) == 4 && offsetof(Event, status) == 8);

template<class Region>
Registers registers(const Region &io) noexcept {
    return {
        &io,
        [](const void *ctx, uint32_t offset) noexcept { return static_cast<const Region *>(ctx)->rd32(offset); },
        [](const void *ctx, uint32_t offset, uint32_t value) noexcept {
            static_cast<const Region *>(ctx)->wr32(offset, value);
        },
    };
}

} // namespace pectin::serial
