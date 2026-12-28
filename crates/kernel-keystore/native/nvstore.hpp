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

struct LoadAttempt {
    uint8_t copy;
    bool partial;
    bool discard_newer;
};

struct RecoveryPlan {
    uint64_t floor;
    uint32_t slots[2];
    LoadAttempt attempts[4];
};

struct CommitPlan {
    uint64_t generation;
    uint32_t target;
    uint32_t slots;
};

enum class WriteStatus : uint32_t { Ready, BadLength, TooLarge, NoSpace };

struct WritePlan {
    WriteStatus status;
    uint32_t position;
    uint32_t slot;
    uint32_t updates;
};

enum class ReadStatus : uint32_t { Ready, BadLength, NotFound };

struct ReadPlan {
    ReadStatus status;
    uint32_t position;
    uint32_t bytes;
    uint32_t padding;
};

enum class SwapStatus : uint32_t { Ready, Unchanged, NotFound };

struct KeyChange {
    int32_t position;
    uint32_t key;
};

struct SwapPlan {
    SwapStatus status;
    KeyChange changes[2];
};

struct ErasePlan {
    bool remove;
    uint32_t position;
    uint32_t remaining;
};

static_assert(sizeof(LoadAttempt) == 3 && alignof(LoadAttempt) == 1);
static_assert(offsetof(LoadAttempt, copy) == 0 && offsetof(LoadAttempt, partial) == 1);
static_assert(offsetof(LoadAttempt, discard_newer) == 2);
static_assert(sizeof(RecoveryPlan) == 32 && alignof(RecoveryPlan) == 8);
static_assert(offsetof(RecoveryPlan, floor) == 0 && offsetof(RecoveryPlan, slots) == 8);
static_assert(offsetof(RecoveryPlan, attempts) == 16);
static_assert(sizeof(CommitPlan) == 16 && alignof(CommitPlan) == 8);
static_assert(offsetof(CommitPlan, generation) == 0 && offsetof(CommitPlan, target) == 8);
static_assert(offsetof(CommitPlan, slots) == 12);
static_assert(sizeof(WritePlan) == 16 && alignof(WritePlan) == 4);
static_assert(offsetof(WritePlan, status) == 0 && offsetof(WritePlan, position) == 4);
static_assert(offsetof(WritePlan, slot) == 8 && offsetof(WritePlan, updates) == 12);
static_assert(sizeof(ReadPlan) == 16 && alignof(ReadPlan) == 4);
static_assert(offsetof(ReadPlan, status) == 0 && offsetof(ReadPlan, position) == 4);
static_assert(offsetof(ReadPlan, bytes) == 8 && offsetof(ReadPlan, padding) == 12);
static_assert(sizeof(KeyChange) == 8 && alignof(KeyChange) == 4);
static_assert(offsetof(KeyChange, position) == 0 && offsetof(KeyChange, key) == 4);
static_assert(sizeof(SwapPlan) == 20 && alignof(SwapPlan) == 4);
static_assert(offsetof(SwapPlan, status) == 0 && offsetof(SwapPlan, changes) == 4);
static_assert(sizeof(ErasePlan) == 12 && alignof(ErasePlan) == 4);
static_assert(offsetof(ErasePlan, remove) == 0 && offsetof(ErasePlan, position) == 4);
static_assert(offsetof(ErasePlan, remaining) == 8);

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
RecoveryPlan pectin_keystore_recovery(const void *pages, const uint64_t *generations, uint64_t floor) noexcept;
CommitPlan pectin_keystore_commit(const void *images, uint32_t count, const uint64_t *generations,
                                  uint64_t floor) noexcept;
int32_t pectin_keystore_find_image(const void *images, uint32_t count, uint32_t key) noexcept;
WritePlan pectin_keystore_plan_write(const void *images, uint32_t count, uint32_t key, uint32_t length,
                                     uint32_t reserved) noexcept;
ReadPlan pectin_keystore_plan_read(const void *images, uint32_t count, uint32_t key, uint32_t length,
                                   bool direct_buffer) noexcept;
SwapPlan pectin_keystore_plan_swap(const void *images, uint32_t count, uint32_t a, uint32_t b) noexcept;
ErasePlan pectin_keystore_plan_erase(const void *images, uint32_t count, uint32_t key) noexcept;
}

} // namespace pectin::nvstore
