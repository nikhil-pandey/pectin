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
static_assert(sizeof(Descriptor) == 12 && alignof(Descriptor) == 4);
static_assert(offsetof(Descriptor, control) == 0 && offsetof(Descriptor, low) == 4);
static_assert(offsetof(Descriptor, high) == 8);
static_assert(sizeof(Segment) == 16 && alignof(Segment) == 8);
static_assert(offsetof(Segment, address) == 0 && offsetof(Segment, bytes) == 8);
extern "C" uint32_t pectin_sdhci_version(uint32_t) noexcept;
extern "C" uint64_t pectin_sdhci_capacity(uint32_t, uint32_t, uint32_t) noexcept;
extern "C" uint32_t pectin_sdhci_internal_clock(uint32_t, uint32_t) noexcept;

struct CardData {
    const uint32_t *words;
    uint32_t version() const noexcept { return pectin_sdhci_version(words[3]); }
    uint64_t capacity() const noexcept { return pectin_sdhci_capacity(words[1], words[2], words[3]); }
};

inline uint32_t internal_clock(uint32_t source, uint32_t target) noexcept {
    return pectin_sdhci_internal_clock(source, target);
}

} // namespace pectin::sdhci
