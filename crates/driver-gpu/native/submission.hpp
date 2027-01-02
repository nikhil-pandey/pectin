#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::v3d {

struct DisplayMapping;
struct BoCreateResult;
enum class Mapping : uint8_t { Invalid, Reuse, Map };
static_assert(sizeof(Mapping) == 1 && uint8_t(Mapping::Invalid) == 0);
static_assert(uint8_t(Mapping::Reuse) == 1 && uint8_t(Mapping::Map) == 2);

extern "C" Mapping pectin_gpu_mapping(uint64_t base, uint64_t bytes, uint64_t physical,
                                       uint32_t handle, uint64_t size) noexcept;
extern "C" bool pectin_gpu_resolve_mapping(Mapping, uint64_t base, const BoCreateResult *,
                                           DisplayMapping *candidate) noexcept;

struct Conversion {
    const void *source;
    uintptr_t owner;
    uint64_t size;
    uint32_t pitch;
    bool used;
};
static_assert(sizeof(Conversion) == 32 && alignof(Conversion) == 8);
static_assert(offsetof(Conversion, source) == 0 && offsetof(Conversion, owner) == 8);
static_assert(offsetof(Conversion, size) == 16 && offsetof(Conversion, pitch) == 24);
static_assert(offsetof(Conversion, used) == 28);

extern "C" bool pectin_gpu_needs_conversion(uint32_t format) noexcept;
// The selected slot stays valid under the BO lock. Return end on a miss.
extern "C" uint32_t pectin_gpu_find_conversion(uint32_t end, const void *source, uintptr_t owner,
                                               uint32_t width, uint32_t height,
                                               Conversion (*read)(uint32_t) noexcept) noexcept;

} // namespace pectin::v3d

namespace pectin::v3d_svc {

struct BusyTime {
    uint64_t cl_us, csd_us, tfu_us;
};

struct Utilization {
    uint8_t device, renderer, tiler;
};

static_assert(sizeof(BusyTime) == 24 && alignof(BusyTime) == 8);
static_assert(offsetof(BusyTime, cl_us) == 0 && offsetof(BusyTime, csd_us) == 8 && offsetof(BusyTime, tfu_us) == 16);
static_assert(sizeof(Utilization) == 3 && alignof(Utilization) == 1);
static_assert(offsetof(Utilization, device) == 0 && offsetof(Utilization, renderer) == 1);
static_assert(offsetof(Utilization, tiler) == 2);

extern "C" Utilization pectin_gpu_utilization(BusyTime current, BusyTime previous, uint64_t elapsed_us) noexcept;
extern "C" bool pectin_gpu_prepare_job(const void *input, size_t size, void *job, size_t required,
                                       bool queued, bool output) noexcept;
extern "C" int32_t pectin_gpu_job_reply(bool queued, uint32_t result, uint64_t value,
                                        uint64_t *output, uint32_t *count) noexcept;
extern "C" bool pectin_gpu_can_publish(uint32_t capacity) noexcept;
extern "C" int32_t pectin_gpu_buffer_reply(const v3d::BoCreateResult *buffer, int32_t failure,
                                           uint64_t *output, uint32_t *count) noexcept;

} // namespace pectin::v3d_svc
