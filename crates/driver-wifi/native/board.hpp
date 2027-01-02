#pragma once

#include <stdint.h>

namespace pectin::wifi {

struct FdtValue {
    const uint8_t *bytes = nullptr;
    uint32_t size = 0;
};

extern "C" {
const uint8_t *pectin_wifi_fdt_property(const uint8_t *, uint32_t, const char *, const char *, uint32_t *) noexcept;
bool pectin_wifi_board_mac(const uint8_t *, uint32_t, uint8_t *) noexcept;
uint32_t pectin_wifi_nvram(uint8_t *, uint32_t, const uint8_t *, uint32_t, const uint8_t *) noexcept;
}

inline FdtValue find_fdt_property(const uint8_t *tree, uint32_t size, const char *path, const char *key) noexcept {
    // Borrow the property directly from the caller's immutable tree copy.
    FdtValue value{};
    value.bytes = pectin_wifi_fdt_property(tree, size, path, key, &value.size);
    return value;
}

inline bool wifi_mac_from_fdt(const uint8_t *tree, uint32_t size, uint8_t (&out)[6]) noexcept {
    return pectin_wifi_board_mac(tree, size, out);
}

inline uint32_t pack_nvram(uint8_t *out, uint32_t capacity, const uint8_t *input, uint32_t length,
                           const uint8_t (&mac)[6]) noexcept {
    return pectin_wifi_nvram(out, capacity, input, length, mac);
}

} // namespace pectin::wifi
