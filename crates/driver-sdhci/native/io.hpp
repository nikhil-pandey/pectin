#pragma once
#include "bus.hpp"
#include "../../driver-storage/native/storage.hpp"

namespace pectin::sdhci {

struct MediaSource {
    uint32_t *active;
    bool *online, *ejected;
    const StartOps *start;
    bool (*root)() noexcept;
    bool (*read_only)() noexcept;
    uint64_t (*capacity)() noexcept;
    uint64_t (*blocks)() noexcept;
    bool (*lock)() noexcept;
    void (*unlock)(bool active) noexcept;
};

static_assert(sizeof(MediaSource) == 80 && alignof(MediaSource) == 8);
static_assert(offsetof(MediaSource, active) == 0 && offsetof(MediaSource, online) == 8);
static_assert(offsetof(MediaSource, ejected) == 16 && offsetof(MediaSource, start) == 24);
static_assert(offsetof(MediaSource, root) == 32 && offsetof(MediaSource, read_only) == 40);
static_assert(offsetof(MediaSource, capacity) == 48 && offsetof(MediaSource, blocks) == 56);
static_assert(offsetof(MediaSource, lock) == 64 && offsetof(MediaSource, unlock) == 72);

extern "C" void pectin_sdhci_install_media(uint64_t *methods, const MediaSource *source) noexcept;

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
