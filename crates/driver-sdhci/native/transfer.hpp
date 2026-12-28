#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci {

struct Descriptor {
    uint32_t control, low, high;
};
struct Segment {
    uint64_t address;
    uint32_t bytes;
};
enum class Transport : uint32_t { pio, adma, adma_counted };
struct Transfer {
    uint32_t size_count, argument, auto_count, command;
};

static_assert(sizeof(Descriptor) == 12 && alignof(Descriptor) == 4);
static_assert(offsetof(Descriptor, control) == 0 && offsetof(Descriptor, low) == 4);
static_assert(offsetof(Descriptor, high) == 8);
static_assert(sizeof(Segment) == 16 && alignof(Segment) == 8);
static_assert(offsetof(Segment, address) == 0 && offsetof(Segment, bytes) == 8);
static_assert(sizeof(Transfer) == 16 && alignof(Transfer) == 4);
static_assert(offsetof(Transfer, size_count) == 0 && offsetof(Transfer, argument) == 4);
static_assert(offsetof(Transfer, auto_count) == 8 && offsetof(Transfer, command) == 12);

extern "C" unsigned pectin_sdhci_describe(Descriptor *, unsigned, const Segment *, unsigned, uint32_t) noexcept;
extern "C" Transfer pectin_sdhci_transfer(uint64_t, uint32_t, bool, bool, Transport) noexcept;
extern "C" uint32_t pectin_sdhci_version(uint32_t) noexcept;
extern "C" uint64_t pectin_sdhci_capacity(uint32_t, uint32_t, uint32_t) noexcept;
extern "C" uint32_t pectin_sdhci_internal_clock(uint32_t, uint32_t) noexcept;

// The table is idle during construction. transfer_adma2_once cleans the
// emitted prefix and programs the controller only after this call returns.
inline unsigned describe(Descriptor *table, unsigned capacity, const Segment *segments,
                         unsigned count, uint32_t bytes) noexcept {
    return pectin_sdhci_describe(table, capacity, segments, count, bytes);
}

inline Transfer transfer(uint64_t lba, uint32_t blocks, bool read, bool high_capacity, Transport path) noexcept {
    return pectin_sdhci_transfer(lba, blocks, read, high_capacity, path);
}

struct CardData {
    const uint32_t *words;
    uint32_t version() const noexcept { return pectin_sdhci_version(words[3]); }
    uint64_t capacity() const noexcept { return pectin_sdhci_capacity(words[1], words[2], words[3]); }
};

inline uint32_t internal_clock(uint32_t source, uint32_t target) noexcept {
    return pectin_sdhci_internal_clock(source, target);
}

} // namespace pectin::sdhci
