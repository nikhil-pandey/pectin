#pragma once

#include <stddef.h>
#include <stdint.h>
#include "vma2_kpi.hpp"
#include "raw_disk.hpp"

namespace pectin::nvstore {

struct StartupDisk {
    storage::RawDiskRef reference;
    uint32_t bus;
};
static_assert(sizeof(StartupDisk) == 40 && alignof(StartupDisk) == 8);
static_assert(offsetof(StartupDisk, reference) == 0 && offsetof(StartupDisk, bus) == 32);

struct Probe {
    StartupDisk disk;
    const char *name;
    uint64_t first;
    uint64_t last;
};
static_assert(sizeof(Probe) == 64 && alignof(Probe) == 8);
static_assert(offsetof(Probe, disk) == 0 && offsetof(Probe, name) == 40);
static_assert(offsetof(Probe, first) == 48 && offsetof(Probe, last) == 56);

// The probe assigns the selected disk once under the EAN lock.
// The allocator can also serve the probe's private GPT buffers.
struct JournalIo {
    void (*fail)() noexcept;
    decltype(&kpi_IOMallocData) allocate;
    decltype(&kpi_IOFreeData) release;
    decltype(&mem_copy) copy;
    decltype(&mem_zero) zero;
    decltype(&kpi_IOMemoryDescriptor_readBytes) read_descriptor;
    decltype(&kpi_IOMemoryDescriptor_writeBytes) write_descriptor;
    StartupDisk disk;
    uint64_t first_lba;
    uint32_t blocks_per_page;
};
static_assert(sizeof(JournalIo) == 112 && alignof(JournalIo) == 8);
static_assert(offsetof(JournalIo, fail) == 0 && offsetof(JournalIo, allocate) == 8);
static_assert(offsetof(JournalIo, release) == 16 && offsetof(JournalIo, copy) == 24);
static_assert(offsetof(JournalIo, zero) == 32 && offsetof(JournalIo, read_descriptor) == 40);
static_assert(offsetof(JournalIo, write_descriptor) == 48 && offsetof(JournalIo, disk) == 56);
static_assert(offsetof(JournalIo, first_lba) == 96 && offsetof(JournalIo, blocks_per_page) == 104);
static_assert(kIOReturnSuccess == 0 && uint32_t(kIOReturnNoMemory) == 0xe00002bd);
static_assert(uint32_t(kIOReturnNoResources) == 0xe00002be && uint32_t(kIOReturnBadArgument) == 0xe00002c2);
static_assert(uint32_t(kIOReturnIOError) == 0xe00002ca && uint32_t(kIOReturnNotFound) == 0xe00002f0);

extern "C" {
const char *pectin_keystore_probe(const JournalIo *, const uint32_t *mode, uint64_t deadline,
                                   Probe *, uint64_t *media_id, char *root_label) noexcept;
const char *pectin_keystore_open(const JournalIo *, const uint8_t *marker, bool rebind, bool *persistent) noexcept;
uint32_t pectin_keystore_info(uint32_t key, bool updates) noexcept;
IOReturn pectin_keystore_read(const JournalIo *, uint32_t key, void *dst, IOMemoryDescriptor *, uint32_t length) noexcept;
IOReturn pectin_keystore_write(const JournalIo *, uint32_t mode, uint32_t key, const void *src, IOMemoryDescriptor *, uint32_t length) noexcept;
IOReturn pectin_keystore_swap(const JournalIo *, uint32_t mode, uint32_t a, uint32_t b) noexcept;
IOReturn pectin_keystore_erase(const JournalIo *, uint32_t mode, uint32_t key) noexcept;
}

} // namespace pectin::nvstore
