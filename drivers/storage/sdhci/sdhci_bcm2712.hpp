#pragma once
/* BCM2712 SDHCI v3.0 (microSD) IOBlockStorageDevice driver for macOS 27.2.1. */

#include "raw_disk.hpp"

namespace pectin::sdhci {

// Raw I/O is restricted to the active startup card.
extern "C" bool pectin_storage_sd_open(const IORegistryEntry *, storage::RawDiskRef &) noexcept;
extern "C" bool pectin_storage_sd_read(const storage::RawDiskRef &, uint64_t, uint32_t, void *) noexcept;
extern "C" bool pectin_storage_sd_write(const storage::RawDiskRef &, uint64_t, uint32_t, const void *) noexcept;
extern "C" bool pectin_storage_sd_sync(const storage::RawDiskRef &) noexcept;

bool register_service() noexcept;
bool is_online() noexcept;
/* Called once IOFindBSDRoot has resolved the root device: publishes any boot-time data card
 * that was held back so the boot disk keeps disk0, and starts the SD_CDET_N hot-plug monitor. */
void root_device_resolved() noexcept;

}  // namespace pectin::sdhci
