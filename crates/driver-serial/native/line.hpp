#pragma once

#include "queue.hpp"
#include "stream.hpp"
#include <stddef.h>

namespace pectin::serial {

struct Line;
enum class QueueOp : uint32_t { Push, Pop };
struct Flow {
    uint32_t flags;
    uint8_t xon, xoff;
    bool paused, throttled;
    uint8_t urgent;
    bool controlPending, awaitingTx;
};
struct Registers {
    const void *context;
    uint32_t (*read)(const void *, uint32_t) noexcept;
    void (*write)(const void *, uint32_t, uint32_t) noexcept;
};

extern "C" {
uint32_t pectin_serial_divisor(Line) noexcept;
bool pectin_serial_valid(Line) noexcept;
uint32_t pectin_serial_format(Line) noexcept;
uint32_t pectin_serial_receive_event(uint32_t sample) noexcept;
uint32_t pectin_serial_queue_flags(uint32_t count, uint32_t capacity) noexcept;
uint8_t pectin_serial_queue_update(Queue *, QueueOp, uint16_t sample) noexcept;
void pectin_serial_pump(const Registers *, Queue *tx, Queue *rx, Flow *, uint32_t flags,
                        bool wired, bool txInterrupt) noexcept;
}

struct Line {
    uint32_t rate, bits, parity, stops;
    bool sendBreak;
    uint32_t divisor() const noexcept { return pectin_serial_divisor(*this); }
    bool valid() const noexcept { return pectin_serial_valid(*this); }
    uint32_t format() const noexcept { return pectin_serial_format(*this); }
};

static_assert(sizeof(Line) == 20 && alignof(Line) == 4);
static_assert(offsetof(Line, rate) == 0 && offsetof(Line, bits) == 4);
static_assert(offsetof(Line, parity) == 8 && offsetof(Line, stops) == 12 && offsetof(Line, sendBreak) == 16);
static_assert(kPdEValidDataByte == 85 && kPdRs232ELineBreak == 249);
static_assert(pd_op(26) == 104 && pd_op(24) == 96 && pd_op(23) == 92);
static_assert(kPdSTxqEmpty == 0x04000000 && kPdSTxqLowWater == 0x02000000);
static_assert(kPdSTxqHighWater == 0x01000000 && kPdSTxqFull == 0x00800000);
static_assert(Queue::capacity == 4096 && kPdSTxEnable == 0x20000000);
static_assert(sizeof(QueueOp) == 4 && alignof(QueueOp) == 4);
static_assert(uint32_t(QueueOp::Push) == 0 && uint32_t(QueueOp::Pop) == 1);
static_assert(kPdSRxEnable == 0x00400000);
static_assert(sizeof(Queue) == 8200 && alignof(Queue) == 4);
static_assert(offsetof(Queue, first) == 0 && offsetof(Queue, count) == 4 && offsetof(Queue, bytes) == 8);
static_assert(sizeof(Flow) == 12 && alignof(Flow) == 4);
static_assert(offsetof(Flow, flags) == 0 && offsetof(Flow, xon) == 4 && offsetof(Flow, xoff) == 5);
static_assert(offsetof(Flow, paused) == 6 && offsetof(Flow, throttled) == 7 && offsetof(Flow, urgent) == 8);
static_assert(offsetof(Flow, controlPending) == 9 && offsetof(Flow, awaitingTx) == 10);
static_assert(sizeof(Registers) == 24 && alignof(Registers) == 8);
static_assert(offsetof(Registers, context) == 0 && offsetof(Registers, read) == 8 && offsetof(Registers, write) == 16);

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

inline unsigned receiveEvent(unsigned sample) noexcept {
    return pectin_serial_receive_event(sample);
}

inline void Queue::push(uint16_t c) { pectin_serial_queue_update(this, QueueOp::Push, c); }
inline uint8_t Queue::pop() { return pectin_serial_queue_update(this, QueueOp::Pop, 0); }
inline unsigned Queue::event() const { return count ? receiveEvent(bytes[first]) : kPdEEoq; }
inline unsigned Queue::flags() const { return pectin_serial_queue_flags(count, capacity); }

} // namespace pectin::serial
