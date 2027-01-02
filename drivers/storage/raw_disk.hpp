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

// The startup probe supplies the IOBlockStorageDriver and whole-disk IOMedia.
// References remain valid for the duration of each synchronous operation.
extern "C" {
bool pectin_storage_usb_open(IORegistryEntry *, const IORegistryEntry *, RawDiskRef &) noexcept;
bool pectin_storage_usb_read(const RawDiskRef &, uint64_t lba, uint32_t blocks, void *) noexcept;
bool pectin_storage_usb_write(const RawDiskRef &, uint64_t lba, uint32_t blocks, const void *) noexcept;
bool pectin_storage_usb_sync(const RawDiskRef &) noexcept;
}

} // namespace pectin::storage
