#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::wifi {

struct CoreRegisters {
    uint32_t registers = 0;
    uint32_t wrapper = 0;
    unsigned revision = 0;
};

struct WlanCores {
    CoreRegisters arm_cr4;
    CoreRegisters sdio;
    CoreRegisters d11[2];
    unsigned d11_count = 0;
};

static_assert(sizeof(CoreRegisters) == 12 && alignof(CoreRegisters) == 4);
static_assert(offsetof(CoreRegisters, registers) == 0 && offsetof(CoreRegisters, wrapper) == 4);
static_assert(offsetof(CoreRegisters, revision) == 8);
static_assert(sizeof(WlanCores) == 52 && alignof(WlanCores) == 4);
static_assert(offsetof(WlanCores, arm_cr4) == 0 && offsetof(WlanCores, sdio) == 12);
static_assert(offsetof(WlanCores, d11) == 24 && offsetof(WlanCores, d11_count) == 48);

} // namespace pectin::wifi
