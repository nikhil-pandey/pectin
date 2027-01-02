#pragma once

#include "cyw43455_station.hpp"

namespace pectin::wifi::native {

// Rust owns the state between worker calls. The station only reads armed.
struct alignas(4) Wpa2Supplicant {
    bool armed{};
    uint8_t state[443]{};

    static constexpr size_t kMaxReplyBytes = 113 + kRsnIeMax;
    enum class Action : uint8_t {
        None, SendM2, InstallPtkGtkAndSendM4, InstallGtkAndSendG2, MicMismatch,
    };
    struct Result {
        Action action = Action::None;
        uint8_t reply[kMaxReplyBytes]{};
        size_t reply_len = 0;
        uint8_t tk[16]{};
        uint8_t gtk[16]{};
        uint8_t rsc[8]{};
        uint8_t gtk_index = 1;
        bool have_gtk = false;
    };
};
static_assert(sizeof(Wpa2Supplicant) == 444 && alignof(Wpa2Supplicant) == 4);
static_assert(offsetof(Wpa2Supplicant, armed) == 0);
using Wpa2Result = Wpa2Supplicant::Result;
static_assert(sizeof(Wpa2Result) == 432 && alignof(Wpa2Result) == 8);
static_assert(offsetof(Wpa2Result, action) == 0 && offsetof(Wpa2Result, reply) == 1);
static_assert(offsetof(Wpa2Result, reply_len) == 376 && offsetof(Wpa2Result, tk) == 384);
static_assert(offsetof(Wpa2Result, gtk) == 400 && offsetof(Wpa2Result, rsc) == 416);
static_assert(offsetof(Wpa2Result, gtk_index) == 424 && offsetof(Wpa2Result, have_gtk) == 425);

using DecryptBlock = bool (*)(const uint8_t *, const uint8_t *, uint8_t *) noexcept;
extern "C" {
void pectin_wifi_wpa2_reset(Wpa2Supplicant *) noexcept;
bool pectin_wifi_wpa2_arm(Wpa2Supplicant *, const uint8_t *, const uint8_t *, const uint8_t *,
                           ByteView, uint64_t) noexcept;
void pectin_wifi_wpa2_associated(Wpa2Supplicant *, ByteView, Wpa2Result *) noexcept;
void pectin_wifi_wpa2_receive(Wpa2Supplicant *, ByteView, DecryptBlock, Wpa2Result *) noexcept;
}

} // namespace pectin::wifi::native
