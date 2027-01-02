#pragma once

#include "darwin_abi.hpp"

namespace pectin {

struct IoPages {
    uint64_t start, length, displacement;
};

static_assert(sizeof(IoPages) == 24 && alignof(IoPages) == 8);
static_assert(offsetof(IoPages, start) == 0 && offsetof(IoPages, length) == 8);
static_assert(offsetof(IoPages, displacement) == 16);

struct IoMapping {
    volatile uint8_t *base = nullptr;
    size_t bytes = 0;
};

static_assert(kHostPageSize == 16384);
static_assert(sizeof(IoMapping) == 16 && alignof(IoMapping) == 8);
static_assert(offsetof(IoMapping, base) == 0 && offsetof(IoMapping, bytes) == 8);

extern "C" bool pectin_iokit_map(IoMapping *, uint64_t, size_t, decltype(&kpi_ml_io_map)) noexcept;

} // namespace pectin
