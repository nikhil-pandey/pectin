#pragma once
#include <stdint.h>

namespace pectin::v3d {

enum class Mapping : uint8_t { Invalid, Reuse, Map };

extern "C" Mapping pectin_gpu_mapping(uint64_t base, uint64_t bytes, uint64_t physical,
                                       uint32_t handle, uint64_t size) noexcept;
extern "C" bool pectin_gpu_conversion(uint32_t pitch, uint64_t size, uint32_t width, uint32_t height) noexcept;

} // namespace pectin::v3d

namespace pectin::v3d_svc {

extern "C" bool pectin_gpu_submit_valid(bool input, uint64_t size, uint64_t required,
                                        bool queued, bool output) noexcept;
extern "C" int32_t pectin_gpu_completion(uint32_t result) noexcept;

} // namespace pectin::v3d_svc
