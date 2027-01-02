#pragma once
/* Board-bound keystore identity and UID0 key derivation for Raspberry Pi 5 (BCM2712).
 *
 * kernel-keystore derives the identity and owns the comparison cases. Hardware collection
 * lives in kernel/runtime/keystore_identity.cpp.
 *
 * Security model:
 *  - Every Raspberry Pi 5 / CM5 / Pi 500+ has factory-fused OTP board revision, MAC address, and
 *    64-bit board serial, read via VideoCore Property Mailbox (Channel 8).
 *  - Optionally, if the user has provisioned an unlocked 256-bit device private key in OTP
 *    (mailbox tag 0x00030081, read-only; pectin never writes OTP), it is mixed into the UID0
 *    derivation (UidSource::BoardOtp).
 *  - On a stock Pi 5 where OTP private key rows are blank (all zeros), UID0 is derived from the
 *    board's factory OTP identity (UidSource::BoardIdentity): unique and stable per board so
 *    disks do not share a public key across devices, though not hardware-isolated like Apple SEP.
 *  - If board identity cannot be read at all, derivation fails closed (UidSource::Unavailable):
 *    no hardcoded fallback key is ever used. */

#include <stddef.h>
#include <stdint.h>

namespace pectin::keystore {

/* On-disk keystore partition format v1 magic. */
inline constexpr char kStoreMagic[8]   = {'P', 'E', 'C', 'T', 'N', 'V', '0', '1'};

enum class UidSource : uint8_t {
    Unavailable   = 0,
    BoardIdentity = 1,
    BoardOtp      = 2,
};

struct HardwareInputs {
    bool has_mac;
    uint8_t mac[6];
    bool has_serial;
    uint64_t serial;
    uint32_t board_rev;
    bool has_otp_key;
    uint8_t otp_key[32];
};

struct BoardKeys {
    UidSource source;
    uint32_t board_rev;
    bool has_serial;
    uint8_t identity[32];   /* public board identity digest */
    uint8_t key_check[16];  /* stored in MetaPage.key_check (never leaks otp_key / uid_key) */
    uint8_t uid_key[32];    /* AES-256 UID0 key (IOAESAccelerator handle 0x7d0) */
};

inline const char *uid_source_name(UidSource s) noexcept {
    switch (s) {
    case UidSource::BoardOtp:      return "board-otp";
    case UidSource::BoardIdentity: return "board-identity";
    case UidSource::Unavailable:   return "unavailable";
    }
    return "unavailable";
}

inline void wipe_bytes(void *p, size_t n) noexcept {
    auto *v = static_cast<volatile uint8_t *>(p);
    for (size_t i = 0; i < n; ++i) v[i] = 0u;
}

/* Runtime initialization (keystore_identity.cpp): queries VideoCore mailbox once and caches the
 * derived keys for IOAESAccelerator (UID0) and PectinNVStoreEAN. Idempotent. */
const BoardKeys &init() noexcept;
const BoardKeys &current() noexcept;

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

} // namespace pectin::keystore
