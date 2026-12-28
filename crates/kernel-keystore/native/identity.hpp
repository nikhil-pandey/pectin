#pragma once

#include "keystore_identity.hpp"

namespace pectin::keystore {

static_assert(sizeof(HardwareInputs) == 56 && alignof(HardwareInputs) == 8);
static_assert(offsetof(HardwareInputs, has_mac) == 0 && offsetof(HardwareInputs, mac) == 1);
static_assert(offsetof(HardwareInputs, has_serial) == 7 && offsetof(HardwareInputs, serial) == 8);
static_assert(offsetof(HardwareInputs, board_rev) == 16 && offsetof(HardwareInputs, has_otp_key) == 20);
static_assert(offsetof(HardwareInputs, otp_key) == 21);

static_assert(sizeof(BoardKeys) == 92 && alignof(BoardKeys) == 4);
static_assert(offsetof(BoardKeys, source) == 0 && offsetof(BoardKeys, board_rev) == 4);
static_assert(offsetof(BoardKeys, has_serial) == 8 && offsetof(BoardKeys, identity) == 9);
static_assert(offsetof(BoardKeys, key_check) == 41 && offsetof(BoardKeys, uid_key) == 57);
static_assert(static_cast<uint8_t>(UidSource::Unavailable) == 0);
static_assert(static_cast<uint8_t>(UidSource::BoardIdentity) == 1);
static_assert(static_cast<uint8_t>(UidSource::BoardOtp) == 2);

extern "C" bool pectin_keystore_derive_keys(const HardwareInputs *in, BoardKeys *out) noexcept;

inline bool derive_keys(const HardwareInputs &in, BoardKeys &out) noexcept {
    // Clear every byte, including padding, before lending the initialized output to Rust.
    wipe_bytes(&out, sizeof(out));
    return pectin_keystore_derive_keys(&in, &out);
}

#if __STDC_HOSTED__
// Preserve the streaming interface used by the existing host SHA-256 vectors.
struct Sha256 {
    uint32_t h[8];
    uint8_t buf[64];
    uint64_t total;
    uint32_t fill;
};
static_assert(sizeof(Sha256) == 112 && alignof(Sha256) == 8);
static_assert(offsetof(Sha256, h) == 0 && offsetof(Sha256, buf) == 32);
static_assert(offsetof(Sha256, total) == 96 && offsetof(Sha256, fill) == 104);

extern "C" {
void pectin_keystore_sha256_init(Sha256 *state) noexcept;
void pectin_keystore_sha256_update(Sha256 *state, const void *data, size_t len) noexcept;
void pectin_keystore_sha256_final(Sha256 *state, uint8_t *out) noexcept;
}

inline void sha256_init(Sha256 &state) noexcept {
    pectin_keystore_sha256_init(&state);
}

inline void sha256_update(Sha256 &state, const void *data, size_t len) noexcept {
    pectin_keystore_sha256_update(&state, data, len);
}

inline void sha256_final(Sha256 &state, uint8_t out[32]) noexcept {
    pectin_keystore_sha256_final(&state, out);
}
#endif

} // namespace pectin::keystore
