#pragma once

#include <stdint.h>

namespace pectin::wifi {

extern "C" {
bool pectin_wifi_board_mac(const uint8_t *, uint32_t, uint8_t *) noexcept;
uint32_t pectin_wifi_nvram(uint8_t *, uint32_t, const uint8_t *, uint32_t, const uint8_t *) noexcept;
}

inline bool wifi_mac_from_fdt(const uint8_t *tree, uint32_t size, uint8_t (&out)[6]) noexcept {
    return pectin_wifi_board_mac(tree, size, out);
}

inline uint32_t pack_nvram(uint8_t *out, uint32_t capacity, const uint8_t *input, uint32_t length,
                           const uint8_t (&mac)[6]) noexcept {
    return pectin_wifi_nvram(out, capacity, input, length, mac);
}

} // namespace pectin::wifi
