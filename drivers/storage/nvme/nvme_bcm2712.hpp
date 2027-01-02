#pragma once
/* BCM2712 PCIe1 x1 Root Complex & NVMe 1.4+ Native Block Storage Driver
 * for macOS 27.2.1 on Raspberry Pi 5.
 *
 * Uses BCM2712's hardware-verified 64 GiB inbound DMA setup (platform::configure_bcm2712_inbound_dma),
 * explicit ARM64 cache maintenance on host block buffers, uncached Admin/IO SQ/CQ rings,
 * SMART/Health telemetry, TRIM/DSM, HMB capability reporting, and CSTS.CFS reset recovery.
 */

#include "identify.hpp"

#include "raw_disk.hpp"
#include "vma2_kpi.hpp"

namespace pectin::nvme {

bool register_nvme() noexcept;
bool is_online() noexcept;
void query_info(ControllerInfo &out) noexcept;
bool read_temperature_millic(uint32_t *out_millic) noexcept;

// Raw sector access for the startup keystore.
extern "C" bool pectin_storage_nvme_open(const IORegistryEntry *provider, storage::RawDiskRef &ref) noexcept;
extern "C" bool pectin_storage_nvme_read(const storage::RawDiskRef &ref, uint64_t lba, uint32_t nblks, void *buf) noexcept;
extern "C" bool pectin_storage_nvme_write(const storage::RawDiskRef &ref, uint64_t lba, uint32_t nblks, const void *buf) noexcept;
extern "C" bool pectin_storage_nvme_sync(const storage::RawDiskRef &ref) noexcept;

} // namespace pectin::nvme
