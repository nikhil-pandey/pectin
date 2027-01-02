#pragma once
#include "gem.hpp"
#include <stddef.h>

namespace pectin::eth::iface {

constexpr size_t nameBytes = 16;
constexpr size_t addressOffset = nameBytes + 2;  // sockaddr length and family
inline unsigned mtu(const void *payload) noexcept {
    if (!payload) return 0;
    uint32_t value = 0;
    __builtin_memcpy(&value, static_cast<const uint8_t *>(payload) + nameBytes, sizeof value);
    return pectin_ethernet_mtu(value);
}

template<class Copy>
int report(Request request, void *payload, bool up, gem::Mode link, Copy copy) noexcept {
    if (!payload || request.operation != Operation::Media) return 22;
    auto *bytes = static_cast<uint8_t *>(payload);
    int capacity;
    __builtin_memcpy(&capacity, bytes + nameBytes + offsetof(Media, count), sizeof capacity);
    if (capacity < 0) return 22;
    const auto plan = pectin_ethernet_media(up, link, capacity);
    const auto &media = plan.media;
    const auto &capabilities = pectin_ethernet_capabilities;
    const int n = plan.copyCount;
    const int result = plan.result;
    __builtin_memcpy(bytes + nameBytes, &media, sizeof media);
    if (!capacity) return 0;

    // The packed public record may place a 64-bit list address at offset 36.
    uint64_t list = 0;
    if (request.pointerWidth == 4) __builtin_memcpy(&list, bytes + request.pointerOffset, 4);
    else __builtin_memcpy(&list, bytes + request.pointerOffset, 8);
    if (list) {
        const int error = copy(capabilities, list, n * sizeof(int));
        if (error) return error;
    }
    return result; // E2BIG, with the required count already reported
}

} // namespace pectin::eth::iface
