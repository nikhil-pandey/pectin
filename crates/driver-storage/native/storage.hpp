#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::storage {

struct Progress {
    uint64_t bytes;
    bool complete;
};

static_assert(sizeof(Progress) == 16 && alignof(Progress) == 8);
static_assert(offsetof(Progress, bytes) == 0 && offsetof(Progress, complete) == 8);

extern "C" {
bool pectin_storage_direct(uint64_t address, bool write) noexcept;
uint64_t pectin_storage_raw_blocks(uint64_t size, uint64_t block_size) noexcept;
bool pectin_storage_raw_range(uint64_t lba, uint32_t count, uint64_t total) noexcept;
}

namespace gpt {

struct Partitions {
    bool hasApfs, hasRoot;
};

static_assert(sizeof(Partitions) == 2 && alignof(Partitions) == 1);
static_assert(offsetof(Partitions, hasApfs) == 0 && offsetof(Partitions, hasRoot) == 1);

} // namespace gpt
} // namespace pectin::storage
