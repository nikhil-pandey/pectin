#pragma once
#include "../../crates/driver-gpu/native/memory.hpp"

namespace pectin::v3d {

// Each reservation starts on a group boundary, even for one page. There
// can only be one candidate buffer for any byte in that group. The buffer
// itself sets the valid byte count, which can end inside the first page.
// Zero denotes a vacant group. Buffer slot zero is encoded as one.
template<class Arena, uint32_t Slots>
struct AddressIndex {
    static_assert(Slots && Slots <= UINT16_MAX);
    static constexpr uint64_t stride = Arena::group * PageTable::unit;
    static constexpr uint64_t extent = uint64_t{1} << 32;
    static_assert(extent % stride == 0 && Arena::base % Arena::group == 0);

    uint16_t entries[extent / stride];

    // Called with the allocator lock, only for reservations returned by
    // Arena::take. Retire the index before returning a range to the arena.
    void assign(PageRange range, uint32_t slot) noexcept {
        fill(range, static_cast<uint16_t>(slot + 1));
    }

    void retire(PageRange range) noexcept { fill(range, 0); }

    template<class Buffer>
    BufferTable table(const Buffer *buffers) const noexcept {
        static_assert(stride == 65536 && sizeof(entries) == 128 * 1024);
        return {entries, buffers, [](const void *data, uint16_t slot) noexcept -> BufferBounds {
            const auto &buffer = static_cast<const Buffer *>(data)[slot];
            if (!buffer.used) return {};
            return {buffer.size_bytes, buffer.gpu_va, true};
        }, Slots};
    }

private:
    void fill(PageRange range, uint16_t value) noexcept {
        for (auto i = range.first / Arena::group; i < range.end / Arena::group; ++i)
            entries[i] = value;
    }
};

} // namespace pectin::v3d
