#pragma once
#include "bus.hpp"
#include "../../driver-storage/native/storage.hpp"

namespace pectin::sdhci {

// The owner retains the mapping, descriptor and controller lock until return.
// Raw requests have no DMA mapping and supply no descriptor.
struct Io {
    void *context;
    void *cache;
    bool (*live)(void *) noexcept;
    void *descriptor;
    bool (*copy)(void *, uint64_t, uint64_t) noexcept;
};

static_assert(sizeof(Io) == 40 && alignof(Io) == 8);
static_assert(offsetof(Io, context) == 0 && offsetof(Io, cache) == 8);
static_assert(offsetof(Io, live) == 16 && offsetof(Io, descriptor) == 24);
static_assert(offsetof(Io, copy) == 32);

extern "C" storage::Progress pectin_sdhci_issue(const bus::Card *, uint64_t first, uint64_t count,
                                                 uint32_t maximum, bool write, const Io *) noexcept;

} // namespace pectin::sdhci
