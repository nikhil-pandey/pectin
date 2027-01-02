#pragma once

#include "cyw43455_station.hpp"

namespace pectin::wifi::native {

// Rust owns the state between worker calls. The station only reads armed.
struct alignas(4) Wpa2Supplicant {
    bool armed{};
    uint8_t state[443]{};
};
static_assert(sizeof(Wpa2Supplicant) == 444 && alignof(Wpa2Supplicant) == 4);
static_assert(offsetof(Wpa2Supplicant, armed) == 0);
// Rust owns the response and retry payload. The native worker still
// checks the active flag and clears all 432 bytes during teardown.
struct alignas(8) PendingEapolReply {
    bool active{};
    uint8_t storage[431]{};
};
static_assert(sizeof(PendingEapolReply) == 432 && alignof(PendingEapolReply) == 8);
static_assert(offsetof(PendingEapolReply, active) == 0);

using DecryptBlock = bool (*)(const uint8_t *, const uint8_t *, uint8_t *) noexcept;
extern "C" {
void pectin_wifi_wpa2_reset(Wpa2Supplicant *) noexcept;
bool pectin_wifi_wpa2_arm(Wpa2Supplicant *, const uint8_t *, const uint8_t *, const uint8_t *,
                           ByteView, uint64_t) noexcept;
}

} // namespace pectin::wifi::native
