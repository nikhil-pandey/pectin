#pragma once
#include <stdint.h>

namespace pectin::serial {
struct Queue {
    static constexpr unsigned capacity=4096;
    unsigned first, count;
    uint16_t bytes[capacity];
    void clear() { first=count=0; }
#ifdef PECTIN_CPP_REFERENCE
    void push(uint16_t c) { bytes[(first+count++)%capacity]=c; }
    uint8_t pop() {
        auto c=bytes[first];
        first=(first+1)%capacity;
        --count;
        return c;
    }
#else
    void push(uint16_t c);
    uint8_t pop();
#endif
    unsigned event() const;
    unsigned flags() const;
};
} // namespace pectin::serial
