#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin {
struct IORegistryEntry;
}

namespace pectin::storage {

// The provider validates the attachment before each keystore transaction.
struct RawDiskRef {
    uint32_t index;
    uint32_t attach_gen;
    uint32_t block_size;
    uint64_t total_blocks;
    uint16_t vid;
    uint16_t pid;
};

static_assert(sizeof(RawDiskRef) == 32 && alignof(RawDiskRef) == 8);
static_assert(offsetof(RawDiskRef, index) == 0 && offsetof(RawDiskRef, attach_gen) == 4);
static_assert(offsetof(RawDiskRef, block_size) == 8 && offsetof(RawDiskRef, total_blocks) == 16);
static_assert(offsetof(RawDiskRef, vid) == 24 && offsetof(RawDiskRef, pid) == 26);

// Notify the EAN probe after publishing an eligible startup disk.
extern "C" void pectin_nv_attached() noexcept;

} // namespace pectin::storage
