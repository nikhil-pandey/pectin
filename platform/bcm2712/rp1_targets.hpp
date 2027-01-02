#pragma once
#include "firmware_tree.hpp"
#include "../../crates/platform-rp1/native/firmware.hpp"

namespace pectin::header {
// A declaration describes board wiring. It is never evidence that a
// peripheral responded. Only direct children of the two supported buses
// are eligible. Copy the first (most specific) compatible before FDT release.
struct Target {
    Target *next;
    char compatible[64];
    uint32_t hz;
    uint8_t address, mode;
    bool spi;
};

static_assert(sizeof(Target) == 80 && alignof(Target) == 8);
static_assert(offsetof(Target, next) == 0 && offsetof(Target, compatible) == 8);
static_assert(offsetof(Target, hz) == 72 && offsetof(Target, address) == 76);
static_assert(offsetof(Target, mode) == 77 && offsetof(Target, spi) == 78);
} // namespace pectin::header
