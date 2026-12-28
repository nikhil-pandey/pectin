#pragma once

#include "queue.hpp"
#include "stream.hpp"
#include <stddef.h>

namespace pectin::serial {

struct Line;
extern "C" {
uint32_t pectin_serial_divisor(Line) noexcept;
bool pectin_serial_valid(Line) noexcept;
uint32_t pectin_serial_format(Line) noexcept;
uint32_t pectin_serial_receive_event(uint32_t sample) noexcept;
uint32_t pectin_serial_queue_flags(uint32_t count, uint32_t capacity) noexcept;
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

inline unsigned receiveEvent(unsigned sample) noexcept {
    return pectin_serial_receive_event(sample);
}

inline unsigned Queue::event() const { return count ? receiveEvent(bytes[first]) : kPdEEoq; }
inline unsigned Queue::flags() const { return pectin_serial_queue_flags(count, capacity); }

} // namespace pectin::serial
