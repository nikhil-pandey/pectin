#pragma once
#include "../../crates/driver-wifi/native/board.hpp"
#include <stddef.h>

// Non-owning view of the bounded firmware copy during platform discovery.
namespace pectin::firmware {
using wifi::FdtValue;

constexpr uint32_t load_be32(const uint8_t *value) noexcept {
    return (static_cast<uint32_t>(value[0]) << 24) | (static_cast<uint32_t>(value[1]) << 16) |
           (static_cast<uint32_t>(value[2]) << 8) | value[3];
}

template <size_t N> bool text(FdtValue v, const char (&s)[N]) noexcept {
    if (!v.bytes || v.size != N) return false;
    for (size_t i = 0; i < N; ++i) if (v.bytes[i] != static_cast<uint8_t>(s[i])) return false;
    return true;
}

struct Tree {
    constexpr Tree(const uint8_t *p, uint32_t n) noexcept : data(p), size(n) {}
    const uint8_t *data;
    uint32_t size;
    FdtValue get(const char *node, const char *key) const noexcept {
        return wifi::find_fdt_property(data, size, node, key);
    }
};
} // namespace pectin::firmware
