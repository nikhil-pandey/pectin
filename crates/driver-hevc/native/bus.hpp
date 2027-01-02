#pragma once
#include "vma2_kpi.hpp"
#include "io_sync.hpp"

namespace pectin::hevc::hw::bus {
// The only permissible windows inside the shared 16 KiB host page.
// Offset 0 is the IOMMU2 controller, 0xa00 the centralized IOMMUC.
enum class Reg : uint32_t {
    control=0, root=4, cap=0x14, shoot=0x18, start=0x1c, end=0x20,
    misc=0x24, illegal=0x30, violation=0x34, debug=0x38, control4=0x100, control5=0x180, shared=0xa00
};
static_assert(kHostPageSize == 0x4000 && 0x1100 + uint32_t(Reg::shared) == 0x1b00);
static_assert(uint32_t(Reg::control) == 0 && uint32_t(Reg::root) == 4 && uint32_t(Reg::cap) == 0x14);
static_assert(uint32_t(Reg::start) == 0x1c && uint32_t(Reg::end) == 0x20);
static_assert(uint32_t(Reg::misc) == 0x24 && uint32_t(Reg::illegal) == 0x30);

extern "C" {
bool pectin_hevc_map(decltype(&kpi_ml_io_map)) noexcept;
uint32_t pectin_hevc_read(Reg) noexcept;
void pectin_hevc_write(Reg, uint32_t value) noexcept;
bool pectin_hevc_flush(Reg, uint32_t value, uint32_t request, uint32_t busy,
                       uint32_t expected, decltype(&now_usec)) noexcept;
void pectin_hevc_acquire(void *, size_t bytes) noexcept;
}
} // namespace pectin::hevc::hw::bus
