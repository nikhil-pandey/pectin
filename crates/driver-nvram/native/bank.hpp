#pragma once

#include <stdint.h>

namespace pectin::nvram {

extern "C" bool pectin_nvram_in_bank(uint64_t offset, uint64_t length, uint64_t size) noexcept;

} // namespace pectin::nvram
