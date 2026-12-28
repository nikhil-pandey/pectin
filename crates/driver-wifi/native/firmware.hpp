#pragma once

namespace pectin::wifi {

static_assert(sizeof(FirmwareDescriptor) == 20 && alignof(FirmwareDescriptor) == 4);
static_assert(offsetof(FirmwareDescriptor, bytes) == 0 && offsetof(FirmwareDescriptor, binary_bytes) == 4);
static_assert(offsetof(FirmwareDescriptor, nvram_bytes) == 8 && offsetof(FirmwareDescriptor, clm_bytes) == 12);
static_assert(offsetof(FirmwareDescriptor, crc32) == 16 && kFirmwareDescriptorSize == 32);

extern "C" bool pectin_wifi_firmware_descriptor(const uint8_t *, uint32_t, uint32_t, FirmwareDescriptor *) noexcept;

inline bool decode_firmware_descriptor(const uint8_t *data, size_t size, FirmwareDescriptor &out) noexcept {
    return data && size == kFirmwareDescriptorSize &&
        pectin_wifi_firmware_descriptor(data, kFirmwarePa, kFirmwareCapacity, &out);
}

} // namespace pectin::wifi
