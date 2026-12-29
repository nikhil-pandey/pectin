#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IoPages;
}

namespace pectin::rp1 {

// The native driver keeps the configuration lock and owns the mappings.
// Test register banks use the same synchronous accessors as the driver.
struct Registers {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
};

static_assert(sizeof(Registers) == 24 && alignof(Registers) == 8);
static_assert(offsetof(Registers, context) == 0 && offsetof(Registers, read) == 8);
static_assert(offsetof(Registers, write) == 16);

template <class IO> Registers registers(IO &io) noexcept {
    return {
        &io,
        [](void *context, uint32_t offset) noexcept { return static_cast<IO *>(context)->rd32(offset); },
        [](void *context, uint32_t offset, uint32_t value) noexcept {
            static_cast<IO *>(context)->wr32(offset, value);
        },
    };
}

extern "C" void pectin_rp1_inbound(const Registers *) noexcept;
extern "C" uint32_t pectin_rp1_link_speed(const uint8_t *, uint32_t) noexcept;
extern "C" uint64_t pectin_rp1_dma(uint64_t) noexcept;
extern "C" bool pectin_rp1_map_message_window(const Registers *, uint64_t mip) noexcept;
extern "C" unsigned pectin_rp1_prepare(const Registers *host, const Registers *table, const Registers *bridge,
                                      uint64_t base, unsigned lastSource, uint64_t pageMask,
                                      bool (*map)(const IoPages *, const IoPages *, const IoPages *,
                                                  uint32_t bankSize, uint32_t mipSize) noexcept) noexcept;
extern "C" uint64_t pectin_rp1_claim(uint64_t active, unsigned count, unsigned line, unsigned vector) noexcept;
extern "C" bool pectin_rp1_program(const Registers *table, const Registers *bridge, const Registers *mip,
                                   unsigned entries, unsigned line, unsigned vector, bool level, unsigned lines) noexcept;
} // namespace pectin::rp1
