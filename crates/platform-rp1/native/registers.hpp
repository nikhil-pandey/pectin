#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::rp1 {

// NVMe owns the PCIe1 mappings during setup.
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
extern "C" uint64_t pectin_rp1_dma(uint64_t) noexcept;
extern "C" bool pectin_rp1_map_message_window(const Registers *, uint64_t mip) noexcept;

} // namespace pectin::rp1
