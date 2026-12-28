#pragma once

#include <stddef.h>
#include <stdint.h>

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

extern "C" {
uint32_t pectin_keystore_crc32(uint32_t crc, const uint8_t *bytes, size_t len) noexcept;
bool pectin_keystore_geometry(uint32_t block_size, uint64_t total_blocks) noexcept;
bool pectin_keystore_gpt_header(uint8_t *block, uint32_t block_size, uint64_t total_blocks, GptTable *table) noexcept;
const char *pectin_keystore_gpt_partition(const GptTable *table, const uint8_t *entries, uint32_t block_size,
                                         const uint8_t *root_uuid, uint64_t *first, uint64_t *last) noexcept;

// MetaPage and Image remain private to nvstore_ean.cpp. Both sides check their layouts.
void pectin_keystore_build_meta(void *page, const char *magic, uint64_t generation, const void *images,
                               uint32_t count) noexcept;
bool pectin_keystore_meta_valid(const void *page, const char *magic) noexcept;
}

} // namespace pectin::nvstore
