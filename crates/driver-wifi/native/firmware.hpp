#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin { struct IoMapping; }

namespace pectin::wifi {

struct FirmwareDescriptor {
    uint32_t bytes;
    uint32_t binary_bytes;
    uint32_t nvram_bytes;
    uint32_t clm_bytes;
    uint32_t crc32;
};

static_assert(sizeof(FirmwareDescriptor) == 20 && alignof(FirmwareDescriptor) == 4);
static_assert(offsetof(FirmwareDescriptor, bytes) == 0 && offsetof(FirmwareDescriptor, binary_bytes) == 4);
static_assert(offsetof(FirmwareDescriptor, nvram_bytes) == 8 && offsetof(FirmwareDescriptor, clm_bytes) == 12);
static_assert(offsetof(FirmwareDescriptor, crc32) == 16);

extern "C" {
bool pectin_wifi_map_firmware(IoMapping *, FirmwareDescriptor *) noexcept;
void pectin_radio_copy_bytes(const IoMapping *, uint32_t, uint8_t *, uint32_t) noexcept;
bool pectin_wifi_read_mac(uint8_t *) noexcept;
uint32_t pectin_wifi_nvram(uint8_t *, uint32_t, const uint8_t *, uint32_t, const uint8_t *) noexcept;
}

} // namespace pectin::wifi
