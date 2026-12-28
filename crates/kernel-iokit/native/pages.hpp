#pragma once

#include "darwin_abi.hpp"

namespace pectin {

struct IoPages {
    uint64_t start, length, displacement;

    static IoPages covering(uint64_t physical, size_t bytes) noexcept;
};

static_assert(sizeof(IoPages) == 24 && alignof(IoPages) == 8);
static_assert(offsetof(IoPages, start) == 0 && offsetof(IoPages, length) == 8);
static_assert(offsetof(IoPages, displacement) == 16);

extern "C" IoPages pectin_iokit_covering(uint64_t physical, size_t bytes, uint64_t mask) noexcept;

inline IoPages IoPages::covering(uint64_t physical, size_t bytes) noexcept {
    constexpr uint64_t mask = kHostPageSize - 1;
    static_assert((kHostPageSize & mask) == 0);
    return pectin_iokit_covering(physical, bytes, mask);
}

} // namespace pectin
