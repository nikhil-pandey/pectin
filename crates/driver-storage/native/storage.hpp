#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::storage {

struct Chunk {
    uint64_t lba, offset;
    uint32_t blocks;
    uint64_t bytes;
};

struct Progress {
    uint64_t bytes;
    bool complete;
};

struct Measurement {
    uint64_t value;
    bool valid;
};

enum class Query : uint8_t { Capacity, Sector, LastBlock };

static_assert(sizeof(Chunk) == 32 && alignof(Chunk) == 8);
static_assert(offsetof(Chunk, lba) == 0 && offsetof(Chunk, offset) == 8);
static_assert(offsetof(Chunk, blocks) == 16 && offsetof(Chunk, bytes) == 24);
static_assert(sizeof(Progress) == 16 && alignof(Progress) == 8);
static_assert(offsetof(Progress, bytes) == 0 && offsetof(Progress, complete) == 8);
static_assert(sizeof(Measurement) == 16 && alignof(Measurement) == 8);
static_assert(offsetof(Measurement, value) == 0 && offsetof(Measurement, valid) == 8);

extern "C" {
Progress pectin_storage_issue(uint64_t first, uint64_t count, uint32_t sector, uint32_t maximum,
                              void *context, bool (*transfer)(void *, Chunk) noexcept) noexcept;
bool pectin_storage_buffered(bool write, void *context, bool (*copy)(void *) noexcept,
                             bool (*device)(void *) noexcept) noexcept;
bool pectin_storage_direct(uint64_t address, bool write) noexcept;
Measurement pectin_storage_geometry(uint64_t blocks, uint32_t sector, bool attached, Query query) noexcept;
uint64_t pectin_storage_raw_blocks(uint64_t size, uint64_t block_size) noexcept;
bool pectin_storage_raw_range(uint64_t lba, uint32_t count, uint64_t total) noexcept;
}

// The controllers retain their locks and ownership of all request and DMA
// buffers. Neither callback nor its stack context survives the synchronous call.
template<class Transfer>
Progress issue(uint64_t first, uint64_t count, uint32_t sector, uint32_t maximum, Transfer transfer) {
    return pectin_storage_issue(first, count, sector, maximum, &transfer, [](void *ctx, Chunk chunk) noexcept {
        return (*static_cast<Transfer *>(ctx))(chunk);
    });
}

template<class Copy, class Device>
bool buffered(Chunk chunk, bool write, Copy copy, Device device) {
    struct Context {
        const Chunk &chunk;
        Copy &copy;
        Device &device;
    } context{chunk, copy, device};
    return pectin_storage_buffered(write, &context,
        [](void *ctx) noexcept {
            auto &c = *static_cast<Context *>(ctx);
            return c.copy(c.chunk.offset, c.chunk.bytes);
        },
        [](void *ctx) noexcept {
            auto &c = *static_cast<Context *>(ctx);
            return c.device(c.chunk.lba, c.chunk.blocks);
        });
}

inline bool direct(uint64_t address, bool write) noexcept {
    return pectin_storage_direct(address, write);
}

namespace gpt {

struct Table {
    uint64_t start;
    uint32_t count, width;
    static Table parse(const uint8_t *header) noexcept;
};

struct Partitions {
    bool hasApfs, hasRoot;
};

static_assert(sizeof(Table) == 16 && alignof(Table) == 8);
static_assert(offsetof(Table, start) == 0 && offsetof(Table, count) == 8 && offsetof(Table, width) == 12);
static_assert(sizeof(Partitions) == 2 && alignof(Partitions) == 1);
static_assert(offsetof(Partitions, hasApfs) == 0 && offsetof(Partitions, hasRoot) == 1);

extern "C" Table pectin_storage_table(const uint8_t *header) noexcept;
extern "C" Partitions pectin_storage_prefix(const uint8_t *data, uint32_t sectors, void *context,
                                            bool (*root)(void *, const uint8_t *) noexcept) noexcept;

inline Table Table::parse(const uint8_t *header) noexcept { return pectin_storage_table(header); }

// The native matcher reads one complete GPT entry from the immutable snapshot.
template<class Match>
Partitions prefix(const uint8_t *data, unsigned sectors, Match root) noexcept {
    return pectin_storage_prefix(data, sectors, &root, [](void *ctx, const uint8_t *entry) noexcept {
        return (*static_cast<Match *>(ctx))(entry);
    });
}

} // namespace gpt
} // namespace pectin::storage
