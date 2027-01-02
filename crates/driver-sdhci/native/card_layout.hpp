#pragma once
#include "../../driver-storage/native/storage.hpp"

namespace pectin::sdhci::bus {
struct Card;
}

namespace pectin::sdhci::card {

constexpr unsigned sector = 512, prefixBlocks = 34, backupBlocks = 33;
constexpr unsigned programmedBytes = 64 * 1024, dmaBytes = 512 * 1024;
static_assert(sector == 512 && prefixBlocks == 34 && backupBlocks == 33);
static_assert((prefixBlocks + backupBlocks) * sector <= programmedBytes);

struct Capacity {
    unsigned bytes;
    constexpr unsigned blocks() const noexcept { return bytes / sector; }
};

// Keep the controller limits paired with the shared block transfer cases.
static_assert(Capacity{dmaBytes}.blocks() == 1024 && Capacity{programmedBytes}.blocks() == 128);

enum class Repair : uint32_t { None, Refused, Failed, Written };
static_assert(sizeof(Repair) == 4 && alignof(Repair) == 4);
static_assert(unsigned(Repair::None) == 0 && unsigned(Repair::Refused) == 1);
static_assert(unsigned(Repair::Failed) == 2 && unsigned(Repair::Written) == 3);

// The slot owns all command and buffer storage until inspection returns.
// The optional recorded GPT UUID remains immutable during inspection.
extern "C" storage::gpt::Partitions pectin_sdhci_inspect(
    const bus::Card *, uint32_t capacityBlocks, uint64_t blocks, bool requested,
    Repair *outcome, const uint8_t recorded[16], void (*copy_header)(uint8_t *) noexcept) noexcept;

// Both a full Rust slice copy and a bytewise loop call a freestanding
// memcpy using XNU's reserved x18. Copy only the verified backup header.
inline void copy_header(uint8_t *data) noexcept {
    const auto *header = data + (prefixBlocks + backupBlocks - 1) * sector;
    for (unsigned i = 0; i < sector; ++i) data[sector + i] = header[i];
}

} // namespace pectin::sdhci::card
