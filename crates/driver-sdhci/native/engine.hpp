#pragma once
#include "transfer.hpp"

namespace pectin::sdhci {

// Callbacks borrow this request only while the controller lock is held.
// The native owner keeps all referenced buffers mapped through completion.
struct RetryRequest {
    uint64_t lba;
    uint32_t count;
    bool read;
    uint8_t *buffer;
    const Segment *segments = nullptr;
    uint32_t segment_count = 0;
    void *cache = nullptr;
};

struct EngineRequest {
    uint64_t lba, descriptor_address;
    uint32_t blocks, capacity;
    bool read, high_capacity, auto_count, dma;
};

struct Scatter {
    Descriptor *table;
    const Segment *segments;
    uint32_t capacity, count;
};

struct EngineOps {
    bool (*wait)(uint32_t, uint32_t) noexcept;
    uint32_t (*read)(uint32_t) noexcept;
    void (*write)(uint32_t, uint32_t) noexcept;
    uint32_t (*poll)(uint32_t, uint64_t, uint32_t) noexcept;
    uint64_t (*deadline)(uint64_t) noexcept;
    bool (*expired)(uint64_t) noexcept;
    void (*pause)(bool) noexcept;
    void (*block)(const RetryRequest *, uint32_t) noexcept;
    Scatter (*scatter)(const RetryRequest *) noexcept;
    void (*clean_table)(uint32_t) noexcept;
    void (*clean_data)(const RetryRequest *, uint32_t) noexcept;
    void (*error)(const RetryRequest *, uint32_t, uint32_t, uint32_t) noexcept;
    void (*timeout)(const RetryRequest *, uint32_t) noexcept;
};

static_assert(sizeof(RetryRequest) == 48 && alignof(RetryRequest) == 8);
static_assert(offsetof(RetryRequest, lba) == 0 && offsetof(RetryRequest, count) == 8);
static_assert(offsetof(RetryRequest, read) == 12 && offsetof(RetryRequest, buffer) == 16);
static_assert(offsetof(RetryRequest, segments) == 24 && offsetof(RetryRequest, segment_count) == 32);
static_assert(offsetof(RetryRequest, cache) == 40);
static_assert(sizeof(EngineRequest) == 32 && alignof(EngineRequest) == 8);
static_assert(offsetof(EngineRequest, lba) == 0 && offsetof(EngineRequest, descriptor_address) == 8);
static_assert(offsetof(EngineRequest, blocks) == 16 && offsetof(EngineRequest, capacity) == 20);
static_assert(offsetof(EngineRequest, read) == 24 && offsetof(EngineRequest, high_capacity) == 25);
static_assert(offsetof(EngineRequest, auto_count) == 26 && offsetof(EngineRequest, dma) == 27);
static_assert(sizeof(Scatter) == 24 && alignof(Scatter) == 8);
static_assert(offsetof(Scatter, table) == 0 && offsetof(Scatter, segments) == 8);
static_assert(offsetof(Scatter, capacity) == 16 && offsetof(Scatter, count) == 20);
static_assert(sizeof(EngineOps) == 104 && alignof(EngineOps) == 8);
static_assert(offsetof(EngineOps, wait) == 0 && offsetof(EngineOps, read) == 8);
static_assert(offsetof(EngineOps, write) == 16 && offsetof(EngineOps, poll) == 24);
static_assert(offsetof(EngineOps, deadline) == 32 && offsetof(EngineOps, expired) == 40);
static_assert(offsetof(EngineOps, pause) == 48 && offsetof(EngineOps, block) == 56);
static_assert(offsetof(EngineOps, scatter) == 64 && offsetof(EngineOps, clean_table) == 72);
static_assert(offsetof(EngineOps, clean_data) == 80 && offsetof(EngineOps, error) == 88);
static_assert(offsetof(EngineOps, timeout) == 96);

extern "C" bool pectin_sdhci_adma(const EngineOps *, const RetryRequest *, EngineRequest) noexcept;

} // namespace pectin::sdhci
