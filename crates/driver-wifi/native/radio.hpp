#pragma once

namespace pectin::boot {

using ReadWord = uint32_t (*)(void *, uint32_t) noexcept;

extern "C" {
bool pectin_bluetooth_hcd_descriptor(const uint8_t *, uint32_t, uint32_t, uint32_t) noexcept;
void pectin_radio_copy_bytes(void *, ReadWord, uint32_t, uint8_t *, uint32_t) noexcept;
uint32_t pectin_radio_firmware_crc32(void *, ReadWord, uint32_t) noexcept;
}

static_assert(kBluetoothHcdDescriptorBytes == 24);

inline bool valid_bluetooth_hcd_descriptor(const uint8_t *bytes, size_t length) noexcept {
    return bytes && length == kBluetoothHcdDescriptorBytes &&
           pectin_bluetooth_hcd_descriptor(bytes, kBluetoothHcdPa, kBluetoothHcdBytes, kBluetoothHcdCrc32);
}

// Both radio drivers retain the mapping and perform the aligned rd32 themselves.
template <typename WordReader>
uint32_t read_radio_word(void *context, uint32_t offset) noexcept {
    return (*static_cast<WordReader *>(context))(offset);
}

template <typename WordReader>
void copy_bytes(WordReader read_word, uint32_t offset, uint8_t *dest, uint32_t size) noexcept {
    pectin_radio_copy_bytes(&read_word, read_radio_word<WordReader>, offset, dest, size);
}

template <typename WordReader>
uint32_t firmware_crc32(WordReader read_word, uint32_t length) noexcept {
    return pectin_radio_firmware_crc32(&read_word, read_radio_word<WordReader>, length);
}

}  // namespace pectin::boot
