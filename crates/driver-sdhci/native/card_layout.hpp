#pragma once
#include <stdint.h>

namespace pectin::sdhci::card {

extern "C" uint32_t pectin_sdhci_checksum(const uint8_t *, unsigned) noexcept;
extern "C" bool pectin_sdhci_backup(const uint8_t *, uint64_t) noexcept;
extern "C" bool pectin_sdhci_reconstruct(uint8_t *, uint64_t, uint64_t, uint32_t, uint32_t) noexcept;

inline uint32_t checksum(const uint8_t *data, unsigned bytes) noexcept {
    return pectin_sdhci_checksum(data, bytes);
}

// inspect checks the buffer size before the first call. Release the borrow
// before reading the tail and wait for completion before lending both regions.
template<class ReadBackup>
bool reconstruct(uint8_t *front, uint64_t blocks, ReadBackup readBackup) noexcept {
    static_assert(sector == 512 && prefixBlocks == 34 && backupBlocks == 33);
    if (!pectin_sdhci_backup(front, blocks)) return false;
    auto *tail = front + prefixBlocks * sector;
    if (!readBackup(blocks - backupBlocks, backupBlocks, tail)) return false;
    const auto *header = tail + (backupBlocks - 1) * sector;
    const auto table = storage::gpt::Table::parse(header);
    if (!pectin_sdhci_reconstruct(front, blocks, table.start, table.count, table.width)) return false;
    // Keep the copy native. The freestanding Rust memcpy uses XNU's reserved x18.
    for (unsigned i = 0; i < sector; ++i) front[sector + i] = header[i];
    return true;
}

} // namespace pectin::sdhci::card
