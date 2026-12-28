#pragma once

#include "queue.hpp"
#include "stream.hpp"
#include <stddef.h>

namespace pectin::serial {

struct Line;
enum class QueueOp : uint32_t { Push, Pop, Receive };
struct Flow {
    uint32_t flags;
    uint8_t xon, xoff;
    bool paused;
};
struct QueueUpdate {
    uint32_t first, count, slot;
    uint8_t byte;
    bool store, paused;
};

extern "C" {
uint32_t pectin_serial_divisor(Line) noexcept;
bool pectin_serial_valid(Line) noexcept;
uint32_t pectin_serial_format(Line) noexcept;
uint32_t pectin_serial_receive_event(uint32_t sample) noexcept;
uint32_t pectin_serial_queue_flags(uint32_t count, uint32_t capacity) noexcept;
QueueUpdate pectin_serial_queue_update(QueueOp, uint32_t first, uint32_t count, uint16_t sample, Flow) noexcept;
bool pectin_serial_transmitting(uint32_t flags, bool paused, uint32_t count) noexcept;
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
static_assert(uint32_t(QueueOp::Push) == 0 && uint32_t(QueueOp::Pop) == 1 && uint32_t(QueueOp::Receive) == 2);
static_assert(sizeof(Flow) == 8 && alignof(Flow) == 4);
static_assert(offsetof(Flow, flags) == 0 && offsetof(Flow, xon) == 4);
static_assert(offsetof(Flow, xoff) == 5 && offsetof(Flow, paused) == 6);
static_assert(sizeof(QueueUpdate) == 16 && alignof(QueueUpdate) == 4);
static_assert(offsetof(QueueUpdate, first) == 0 && offsetof(QueueUpdate, count) == 4);
static_assert(offsetof(QueueUpdate, slot) == 8 && offsetof(QueueUpdate, byte) == 12);
static_assert(offsetof(QueueUpdate, store) == 13 && offsetof(QueueUpdate, paused) == 14);

inline unsigned receiveEvent(unsigned sample) noexcept {
    return pectin_serial_receive_event(sample);
}

// Keep the 16-bit samples in the native port. Only pop narrows to a byte.
inline QueueUpdate updateQueue(Queue &queue, QueueOp op, uint16_t sample, Flow flow = {}) noexcept {
    const auto next = pectin_serial_queue_update(op, queue.first, queue.count, sample, flow);
    queue.first = next.first;
    queue.count = next.count;
    if (next.store) queue.bytes[next.slot] = sample;
    return next;
}

inline void Queue::push(uint16_t c) { updateQueue(*this, QueueOp::Push, c); }
inline uint8_t Queue::pop() { return updateQueue(*this, QueueOp::Pop, bytes[first]).byte; }
inline unsigned Queue::event() const { return count ? receiveEvent(bytes[first]) : kPdEEoq; }
inline unsigned Queue::flags() const { return pectin_serial_queue_flags(count, capacity); }

} // namespace pectin::serial
