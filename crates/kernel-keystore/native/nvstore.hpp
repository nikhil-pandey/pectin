#pragma once

#include <stddef.h>
#include <stdint.h>
#include "vma2_kpi.hpp"

namespace pectin::nvstore {

struct GptTable {
    uint64_t lba;
    uint64_t usable_first;
    uint64_t usable_last;
    uint32_t blocks;
    uint32_t bytes;
    uint32_t entry_size;
    uint32_t crc;
};
static_assert(sizeof(GptTable) == 40 && alignof(GptTable) == 8);
static_assert(offsetof(GptTable, lba) == 0 && offsetof(GptTable, usable_first) == 8);
static_assert(offsetof(GptTable, usable_last) == 16 && offsetof(GptTable, blocks) == 24);
static_assert(offsetof(GptTable, bytes) == 28 && offsetof(GptTable, entry_size) == 32 && offsetof(GptTable, crc) == 36);

// The native owner supplies the selected disk, descriptor and allocation methods.
// Every operation runs synchronously under its IO lock.
struct JournalIo {
    bool (*read)(uint32_t page, uint32_t count, void *out) noexcept;
    bool (*write_sync)(uint32_t page, uint32_t count, const void *data) noexcept;
    void (*fail)() noexcept;
    decltype(&kpi_IOMallocData) allocate;
    decltype(&kpi_IOFreeData) release;
    decltype(&mem_copy) copy;
    decltype(&mem_zero) zero;
    decltype(&kpi_IOMemoryDescriptor_readBytes) read_descriptor;
    decltype(&kpi_IOMemoryDescriptor_writeBytes) write_descriptor;
};
static_assert(sizeof(JournalIo) == 72 && alignof(JournalIo) == 8);
static_assert(offsetof(JournalIo, read) == 0 && offsetof(JournalIo, write_sync) == 8);
static_assert(offsetof(JournalIo, fail) == 16 && offsetof(JournalIo, allocate) == 24);
static_assert(offsetof(JournalIo, release) == 32 && offsetof(JournalIo, copy) == 40);
static_assert(offsetof(JournalIo, zero) == 48 && offsetof(JournalIo, read_descriptor) == 56);
static_assert(offsetof(JournalIo, write_descriptor) == 64);
static_assert(kIOReturnSuccess == 0 && uint32_t(kIOReturnNoMemory) == 0xe00002bd);
static_assert(uint32_t(kIOReturnNoResources) == 0xe00002be && uint32_t(kIOReturnBadArgument) == 0xe00002c2);
static_assert(uint32_t(kIOReturnIOError) == 0xe00002ca && uint32_t(kIOReturnNotFound) == 0xe00002f0);

extern "C" {
bool pectin_keystore_geometry(uint32_t block_size, uint64_t total_blocks) noexcept;
bool pectin_keystore_gpt_header(uint8_t *block, uint32_t block_size, uint64_t total_blocks, GptTable *table) noexcept;
const char *pectin_keystore_gpt_partition(const GptTable *table, const uint8_t *entries, uint32_t block_size,
                                         const uint8_t *root_uuid, uint64_t *first, uint64_t *last) noexcept;

const char *pectin_keystore_open(const JournalIo *, const uint8_t *marker, bool rebind, bool *persistent) noexcept;
uint32_t pectin_keystore_info(uint32_t key, bool updates) noexcept;
IOReturn pectin_keystore_read(const JournalIo *, uint32_t key, void *dst, IOMemoryDescriptor *, uint32_t length) noexcept;
IOReturn pectin_keystore_write(const JournalIo *, uint32_t mode, uint32_t key, const void *src, IOMemoryDescriptor *, uint32_t length) noexcept;
IOReturn pectin_keystore_swap(const JournalIo *, uint32_t mode, uint32_t a, uint32_t b) noexcept;
IOReturn pectin_keystore_erase(const JournalIo *, uint32_t mode, uint32_t key) noexcept;
}

} // namespace pectin::nvstore
