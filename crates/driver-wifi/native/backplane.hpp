#pragma once

#include <stddef.h>

namespace pectin::wifi {

static_assert(sizeof(CoreRegisters) == 12 && alignof(CoreRegisters) == 4);
static_assert(offsetof(CoreRegisters, registers) == 0 && offsetof(CoreRegisters, wrapper) == 4);
static_assert(offsetof(CoreRegisters, revision) == 8);
static_assert(sizeof(WlanCores) == 52 && alignof(WlanCores) == 4);
static_assert(offsetof(WlanCores, arm_cr4) == 0 && offsetof(WlanCores, sdio) == 12);
static_assert(offsetof(WlanCores, d11) == 24 && offsetof(WlanCores, d11_count) == 48);

extern "C" bool pectin_wifi_cores(void *, bool (*)(void *, uint32_t, uint32_t *) noexcept,
                                  uint32_t, WlanCores *) noexcept;

template <typename Reader>
bool read_wlan_cores(Reader read32, uint32_t erom, WlanCores &out) noexcept {
    // Native code owns the backplane and performs each requested read synchronously.
    WlanCores found{};
    const bool valid = pectin_wifi_cores(&read32, [](void *context, uint32_t addr, uint32_t *word) noexcept {
        return (*static_cast<Reader *>(context))(addr, *word);
    }, erom, &found);
    if (valid) out = found;
    return valid;
}

} // namespace pectin::wifi
