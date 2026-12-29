#pragma once
#include <stdint.h>

namespace pectin::sdhci::card {

static_assert(sector == 512 && prefixBlocks == 34 && backupBlocks == 33);
static_assert(sizeof(Repair) == 4 && alignof(Repair) == 4);
static_assert(unsigned(Repair::None) == 0 && unsigned(Repair::Refused) == 1);
static_assert(unsigned(Repair::Failed) == 2 && unsigned(Repair::Written) == 3);

using TransferFn = bool (*)(void *, uint64_t, uint32_t, bool, uint8_t *) noexcept;
extern "C" storage::gpt::Partitions pectin_storage_inspect(
    uint8_t *front, uint32_t capacityBlocks, uint64_t blocks, bool requested, Repair *outcome,
    const uint8_t recorded[16], void *context, TransferFn transfer) noexcept;

// The controller lock covers all transfers. Lend the initialized prefix only
// between completions and the optional GPT UUID until the inspection returns.
template<class Transfer>
storage::gpt::Partitions inspect(uint8_t *front, Capacity capacity, uint64_t blocks, bool requested,
                                 Repair &outcome, Transfer transfer, const uint8_t recorded[16]) noexcept {
    return pectin_storage_inspect(front, capacity.blocks(), blocks, requested, &outcome, recorded,
        &transfer, [](void *context, uint64_t lba, uint32_t count, bool read, uint8_t *data) noexcept {
            if (!read) {
                // Only the verified backup header is written to the primary slot.
                // Keep the copy native. The freestanding Rust memcpy uses XNU's reserved x18.
                const auto *header = data + (prefixBlocks + backupBlocks - 1) * sector;
                for (unsigned i = 0; i < sector; ++i) data[sector + i] = header[i];
            }
            return (*static_cast<Transfer *>(context))(lba, count, read, data);
        });
}

} // namespace pectin::sdhci::card
