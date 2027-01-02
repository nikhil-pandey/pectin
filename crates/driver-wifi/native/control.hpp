#pragma once

namespace pectin::wifi {

static_assert(kSdpcmHeader == 12 && kBcdcHeader == 16);
static_assert(kSdpcmFirstRead == 64 && kSdioF2Block == 512);
static_assert(kSdpcmRxMaximum == 2048 && kSdpcmGlomMaximum == 32768 && kSdpcmGlomFrames == 64);
static_assert(sizeof(SdpcmHeader) == 8 && alignof(SdpcmHeader) == 2);
static_assert(offsetof(SdpcmHeader, size) == 0 && offsetof(SdpcmHeader, channel) == 2);
static_assert(offsetof(SdpcmHeader, offset) == 3 && offsetof(SdpcmHeader, credit) == 4);
static_assert(offsetof(SdpcmHeader, flow) == 5 && offsetof(SdpcmHeader, descriptor) == 6);
static_assert(sizeof(SdpcmGlom) == 136 && alignof(SdpcmGlom) == 4);
static_assert(offsetof(SdpcmGlom, segments) == 0 && offsetof(SdpcmGlom, count) == 128);
static_assert(offsetof(SdpcmGlom, bytes) == 132);

extern "C" {
void pectin_wifi_pack_header(uint8_t *, uint16_t, uint8_t) noexcept;
void pectin_wifi_pack_bcdc(uint8_t *, uint32_t, uint32_t, uint16_t, bool) noexcept;
bool pectin_wifi_match_bcdc(const uint8_t *, uint32_t, uint16_t, uint32_t *) noexcept;
}

inline void pack_sdpcm_control(uint8_t *frame, uint16_t size, uint8_t sequence) noexcept {
    pectin_wifi_pack_header(frame, size, sequence);
}

inline void pack_bcdc(uint8_t *header, uint32_t command, uint32_t bytes, uint16_t id, bool set) noexcept {
    pectin_wifi_pack_bcdc(header, command, bytes, id, set);
}

inline bool match_bcdc(const uint8_t *message, size_t length, uint32_t command, uint16_t id, uint32_t &status) noexcept {
    return message && length >= kBcdcHeader && pectin_wifi_match_bcdc(message, command, id, &status);
}

} // namespace pectin::wifi
