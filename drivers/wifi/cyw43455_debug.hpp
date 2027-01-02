#pragma once

#include "firmware.hpp"
#include "vma2_kpi.hpp"

namespace pectin::wifi {

bool start_debug_station(bool is_d0, const MmioRegion &firmware, const FirmwareDescriptor &descriptor) noexcept;

} // namespace pectin::wifi
