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

} // namespace pectin::keystore
