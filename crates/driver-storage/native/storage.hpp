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

struct Request {
    void *context;
    bool (*transfer)(void *, Chunk) noexcept;
    bool (*copy)(void *, uint64_t, uint64_t) noexcept;
};

static_assert(sizeof(Chunk) == 32 && alignof(Chunk) == 8);
static_assert(offsetof(Chunk, lba) == 0 && offsetof(Chunk, offset) == 8);
static_assert(offsetof(Chunk, blocks) == 16 && offsetof(Chunk, bytes) == 24);
static_assert(sizeof(Progress) == 16 && alignof(Progress) == 8);
static_assert(offsetof(Progress, bytes) == 0 && offsetof(Progress, complete) == 8);
static_assert(sizeof(Measurement) == 16 && alignof(Measurement) == 8);
static_assert(offsetof(Measurement, value) == 0 && offsetof(Measurement, valid) == 8);
static_assert(sizeof(Request) == 24 && alignof(Request) == 8);
static_assert(offsetof(Request, context) == 0 && offsetof(Request, transfer) == 8);
static_assert(offsetof(Request, copy) == 16);

extern "C" {
Progress pectin_storage_issue(uint64_t first, uint64_t count, uint32_t sector, uint32_t maximum,
                              bool write, const Request *request) noexcept;
bool pectin_storage_direct(uint64_t address, bool write) noexcept;
Measurement pectin_storage_geometry(uint64_t blocks, uint32_t sector, bool attached, Query query) noexcept;
uint64_t pectin_storage_raw_blocks(uint64_t size, uint64_t block_size) noexcept;
bool pectin_storage_raw_range(uint64_t lba, uint32_t count, uint64_t total) noexcept;
}

// The controllers retain their locks and ownership of all request and DMA
// buffers. Neither callback nor its stack context survives the synchronous call.
template<class Transfer>
Progress issue(uint64_t first, uint64_t count, uint32_t sector, uint32_t maximum, Transfer transfer) {
    const Request request{&transfer, [](void *ctx, Chunk chunk) noexcept {
        return (*static_cast<Transfer *>(ctx))(chunk);
    }, nullptr};
    return pectin_storage_issue(first, count, sector, maximum, false, &request);
}

template<class Copy, class Device>
Progress buffered(uint64_t first, uint64_t count, uint32_t sector, uint32_t maximum,
                  bool write, Copy copy, Device device) {
    struct Context {
        Copy &copy;
        Device &device;
    } context{copy, device};
    const Request request{&context,
        [](void *ctx, Chunk chunk) noexcept {
            return static_cast<Context *>(ctx)->device(chunk.lba, chunk.blocks);
        },
        [](void *ctx, uint64_t offset, uint64_t bytes) noexcept {
            return static_cast<Context *>(ctx)->copy(offset, bytes);
        }};
    return pectin_storage_issue(first, count, sector, maximum, write, &request);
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
