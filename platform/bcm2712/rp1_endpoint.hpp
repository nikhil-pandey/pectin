#pragma once
#include "pcie.hpp"

namespace pectin {
struct IOLock;
}

namespace pectin::rp1 {

struct Endpoint {
    uint64_t base;
    uint32_t id, classRevision, subsystem;
    uint16_t link;
};

IOLock *configuration_lock() noexcept;
Endpoint acquire() noexcept;

extern "C" Endpoint pectin_rp1_discover(const Registers *) noexcept;
static_assert(sizeof(Endpoint) == 24 && alignof(Endpoint) == 8);
static_assert(offsetof(Endpoint, base) == 0 && offsetof(Endpoint, id) == 8);
static_assert(offsetof(Endpoint, classRevision) == 12 && offsetof(Endpoint, subsystem) == 16);
static_assert(offsetof(Endpoint, link) == 20);

template <class Registers> Endpoint discover(Registers &host) {
    const auto io = registers(host);
    return pectin_rp1_discover(&io);
}
} // namespace pectin::rp1
