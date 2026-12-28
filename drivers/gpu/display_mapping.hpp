#pragma once
#include "v3d71_hw.hpp"
#ifndef PECTIN_CPP_REFERENCE
#include "../../crates/driver-gpu/native/submission.hpp"
#endif

namespace pectin::v3d {

// Each display buffer has its own slot. Serialize access under the V3D lock.
// The BO table owns the underlying pages, including any previous generation.
struct DisplayMapping {
    uint64_t physical;
    BoCreateResult buffer;

    bool owns(uint32_t handle) const noexcept {
        return handle && buffer.handle == handle;
    }

    bool contains(uint32_t address) const noexcept {
        return buffer.handle && address >= buffer.gpu_va &&
               address - buffer.gpu_va < buffer.aligned_size;
    }

    template<class Map>
    bool resolve(uint64_t base, size_t bytes, BoCreateResult &out, Map map) noexcept {
#ifdef PECTIN_CPP_REFERENCE
        if (!base || !bytes) return false;
        if (!buffer.handle || physical != base || bytes > buffer.aligned_size) {
#else
        const auto action = pectin_gpu_mapping(base, bytes, physical, buffer.handle, buffer.aligned_size);
        if (action == Mapping::Invalid) return false;
        if (action == Mapping::Map) {
#endif
            const auto *bo = map(base, bytes);
            if (!bo) return false;
            physical = base;
            buffer = {bo->handle, bo->gpu_va, bo->size_bytes};
        }
        out = buffer;
        return true;
    }
};

} // namespace pectin::v3d
