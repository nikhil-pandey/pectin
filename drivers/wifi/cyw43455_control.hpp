#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::wifi {

inline constexpr uint8_t kSdpcmControlChannel = 0;
inline constexpr uint8_t kSdpcmEventChannel = 1;

constexpr uint16_t load_le16(const uint8_t *bytes) noexcept {
    return static_cast<uint16_t>(bytes[0] | (static_cast<uint16_t>(bytes[1]) << 8));
}

struct ByteView {
    const uint8_t *bytes;
    size_t count;
};

static_assert(sizeof(ByteView) == 16 && alignof(ByteView) == 8);
static_assert(offsetof(ByteView, bytes) == 0 && offsetof(ByteView, count) == 8);

inline constexpr unsigned kSdpcmHeader = 12;
inline constexpr unsigned kBcdcHeader = 16;
inline constexpr unsigned kControlPayloadMax = 2048;
inline constexpr unsigned kSdpcmRxMaximum = 2048;
inline constexpr unsigned kSdioF2Block = 512;
inline constexpr unsigned kSdpcmFirstRead = 64;
inline constexpr unsigned kSdpcmDataChannel = 2;
inline constexpr unsigned kSdpcmGlomChannel = 3;
inline constexpr unsigned kSdpcmGlomMaximum = 32768;
inline constexpr unsigned kSdpcmGlomFrames = 64;

constexpr unsigned sdpcm_round_block(unsigned bytes) noexcept {
    return (bytes + kSdioF2Block - 1) & ~(kSdioF2Block - 1);
}

inline constexpr unsigned kControlFrameMax = sdpcm_round_block(kSdpcmHeader + kBcdcHeader + kControlPayloadMax);
inline constexpr unsigned kControlRxMaximum = kSdpcmFirstRead +
    sdpcm_round_block(kSdpcmHeader + kBcdcHeader + kControlPayloadMax - kSdpcmFirstRead);

constexpr void store_le16(uint8_t *bytes, uint16_t value) noexcept {
    bytes[0] = static_cast<uint8_t>(value);
    bytes[1] = static_cast<uint8_t>(value >> 8);
}

inline constexpr uint32_t kGetIovar = 262;
inline constexpr uint32_t kSetIovar = 263;

constexpr uint32_t load_le32(const uint8_t *bytes) noexcept {
    return bytes[0] | (static_cast<uint32_t>(bytes[1]) << 8) |
           (static_cast<uint32_t>(bytes[2]) << 16) | (static_cast<uint32_t>(bytes[3]) << 24);
}

constexpr void store_le32(uint8_t *bytes, uint32_t value) noexcept {
    bytes[0] = static_cast<uint8_t>(value);
    bytes[1] = static_cast<uint8_t>(value >> 8);
    bytes[2] = static_cast<uint8_t>(value >> 16);
    bytes[3] = static_cast<uint8_t>(value >> 24);
}

} // namespace pectin::wifi
