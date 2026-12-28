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
unsigned pectin_wifi_remaining(unsigned, unsigned) noexcept;
uint8_t pectin_wifi_credit(uint8_t, uint8_t) noexcept;
bool pectin_wifi_header(const uint8_t *, unsigned, SdpcmHeader *) noexcept;
bool pectin_wifi_glom_descriptor(const uint8_t *, unsigned, SdpcmGlom *) noexcept;
bool pectin_wifi_subframe(const uint8_t *, unsigned, SdpcmHeader *) noexcept;
bool pectin_wifi_validate_glom(const uint8_t *, const SdpcmGlom *, SdpcmHeader *) noexcept;
void pectin_wifi_pack_bcdc(uint8_t *, uint32_t, uint32_t, uint16_t, bool) noexcept;
bool pectin_wifi_match_bcdc(const uint8_t *, uint32_t, uint16_t, uint32_t *) noexcept;
}

inline void pack_sdpcm_control(uint8_t *frame, uint16_t size, uint8_t sequence) noexcept {
    pectin_wifi_pack_header(frame, size, sequence);
}

inline unsigned sdpcm_remaining(unsigned bytes, unsigned capacity = kSdpcmRxMaximum) noexcept {
    return pectin_wifi_remaining(bytes, capacity);
}

inline bool parse_sdpcm_header(const uint8_t *frame, size_t available, SdpcmHeader &out,
                               unsigned limit = kSdpcmRxMaximum) noexcept {
    return frame && available >= kSdpcmHeader && pectin_wifi_header(frame, limit, &out);
}

inline bool parse_sdpcm_glom_descriptor(const uint8_t *bytes, unsigned count, SdpcmGlom &glom) noexcept {
    return pectin_wifi_glom_descriptor(bytes, count, &glom);
}

inline bool sdpcm_glom_subframe(const uint8_t *buffer, unsigned offset, unsigned segment, SdpcmHeader &frame) noexcept {
    return buffer && segment >= kSdpcmHeader && pectin_wifi_subframe(buffer + offset, segment, &frame);
}

inline bool validate_sdpcm_glom(const uint8_t *buffer, const SdpcmGlom &glom, SdpcmHeader &outer) noexcept {
    return pectin_wifi_validate_glom(buffer, &glom, &outer);
}

inline void pack_bcdc(uint8_t *header, uint32_t command, uint32_t bytes, uint16_t id, bool set) noexcept {
    pectin_wifi_pack_bcdc(header, command, bytes, id, set);
}

inline bool match_bcdc(const uint8_t *message, size_t length, uint32_t command, uint16_t id, uint32_t &status) noexcept {
    return message && length >= kBcdcHeader && pectin_wifi_match_bcdc(message, command, id, &status);
}

} // namespace pectin::wifi
