#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::wifi {

// Stage 1 reserves the region up to the Bluetooth HCD handoff for Wi-Fi.
inline constexpr uint32_t kFirmwarePa = 0x42e00000u;
inline constexpr uint32_t kFirmwareCapacity = 0x42ef0000u - kFirmwarePa;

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

extern "C" bool pectin_wifi_firmware_descriptor(const uint8_t *, size_t, uint32_t, uint32_t, FirmwareDescriptor *) noexcept;

inline bool decode_firmware_descriptor(const uint8_t *data, size_t size, FirmwareDescriptor &out) noexcept {
    return pectin_wifi_firmware_descriptor(data, size, kFirmwarePa, kFirmwareCapacity, &out);
}

} // namespace pectin::wifi
