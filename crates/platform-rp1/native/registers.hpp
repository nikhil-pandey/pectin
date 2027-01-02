#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IoPages;
}

namespace pectin::rp1 {

// The native driver keeps the configuration lock and owns the mappings.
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

struct MsiState {
    uint64_t active, window;
    uint32_t count;
};
static_assert(sizeof(MsiState) == 24 && alignof(MsiState) == 8);
static_assert(offsetof(MsiState, active) == 0 && offsetof(MsiState, window) == 8);
static_assert(offsetof(MsiState, count) == 16);

struct MsiBanks {
    Registers table, bridge, mip;
};
static_assert(sizeof(MsiBanks) == 72 && alignof(MsiBanks) == 8);
static_assert(offsetof(MsiBanks, table) == 0 && offsetof(MsiBanks, bridge) == 24);
static_assert(offsetof(MsiBanks, mip) == 48);

extern "C" bool pectin_rp1_prepare(MsiState *, const Registers *host, const MsiBanks *,
                                   uint64_t hostBase, uint64_t base, unsigned lastSource, uint64_t pageMask,
                                   bool (*map)(void *, const IoPages *, size_t) noexcept) noexcept;
extern "C" bool pectin_rp1_route(MsiState *, const MsiBanks *, unsigned line, unsigned vector,
                                 bool level, unsigned lines, bool (*relay)(unsigned, bool) noexcept) noexcept;
} // namespace pectin::rp1
