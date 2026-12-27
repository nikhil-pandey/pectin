// SPDX-License-Identifier: MIT
#ifndef AUDIO_IMAGE_HPP
#define AUDIO_IMAGE_HPP

#include <stdint.h>

namespace audio_image {

struct Image {
    uint32_t words[9];
};

// Accept an LPCM frame that names only the channel count and the speakers.
[[nodiscard]] constexpr bool encode(const uint8_t (&input)[14], Image& out) noexcept {
    constexpr uint8_t header[] = {0x84, 0x01, 0x0a};
    uint32_t sum = 0;
    for (unsigned i = 0; i < sizeof input; ++i) {
        sum += input[i];
        if (i < sizeof header ? input[i] != header[i] : i != 3 && i != 4 && i != 7 && input[i] != 0) {
            return false;
        }
    }
    if (sum % 256 != 0 || input[4] == 0 || input[4] > 7) {
        return false;
    }

    out = Image{{0x000a0184u, input[3] | uint32_t{input[4]} << 8, input[7]}};
    return true;
}

} // namespace audio_image

#endif
