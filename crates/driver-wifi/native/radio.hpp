#pragma once

namespace pectin::boot {

using ReadWord = uint32_t (*)(void *, uint32_t) noexcept;

extern "C" {
void pectin_radio_copy_bytes(void *, ReadWord, uint32_t, uint8_t *, uint32_t) noexcept;
uint32_t pectin_radio_firmware_crc32(void *, ReadWord, uint32_t) noexcept;
}

// The Wi-Fi driver retains the mapping and performs aligned rd32 reads.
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
