#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::storage {

struct Progress {
    uint64_t bytes;
    bool complete;
};

struct Measurement {
    uint64_t value;
    bool valid;
};

enum class Query : uint8_t { Capacity, Sector, LastBlock };

static_assert(sizeof(Progress) == 16 && alignof(Progress) == 8);
static_assert(offsetof(Progress, bytes) == 0 && offsetof(Progress, complete) == 8);
static_assert(sizeof(Measurement) == 16 && alignof(Measurement) == 8);
static_assert(offsetof(Measurement, value) == 0 && offsetof(Measurement, valid) == 8);

extern "C" {
bool pectin_storage_direct(uint64_t address, bool write) noexcept;
Measurement pectin_storage_geometry(uint64_t blocks, uint32_t sector, bool attached, Query query) noexcept;
uint64_t pectin_storage_raw_blocks(uint64_t size, uint64_t block_size) noexcept;
bool pectin_storage_raw_range(uint64_t lba, uint32_t count, uint64_t total) noexcept;
}

inline bool direct(uint64_t address, bool write) noexcept {
    return pectin_storage_direct(address, write);
}

namespace gpt {

struct Partitions {
    bool hasApfs, hasRoot;
};

static_assert(sizeof(Partitions) == 2 && alignof(Partitions) == 1);
static_assert(offsetof(Partitions, hasApfs) == 0 && offsetof(Partitions, hasRoot) == 1);

} // namespace gpt
} // namespace pectin::storage
