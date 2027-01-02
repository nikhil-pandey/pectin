#pragma once
/* Board-bound keystore identity and UID0 key derivation for Raspberry Pi 5 (BCM2712).
 *
 * kernel-keystore owns the property reads, derivation and boot cache. The mailbox owner
 * supplies the platform channel, revision cache and native callbacks.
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

namespace pectin::mbox::property { struct Channel; }

namespace pectin::keystore {

/* On-disk keystore partition format v1 magic. */
inline constexpr char kStoreMagic[8]   = {'P', 'E', 'C', 'T', 'N', 'V', '0', '1'};

enum class UidSource : uint8_t {
    Unavailable   = 0,
    BoardIdentity = 1,
    BoardOtp      = 2,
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

// The serial startup path initializes the cache before publishing the AES service.
const BoardKeys &init() noexcept;

static_assert(sizeof(BoardKeys) == 92 && alignof(BoardKeys) == 4);
static_assert(offsetof(BoardKeys, source) == 0 && offsetof(BoardKeys, board_rev) == 4);
static_assert(offsetof(BoardKeys, has_serial) == 8 && offsetof(BoardKeys, identity) == 9);
static_assert(offsetof(BoardKeys, key_check) == 41 && offsetof(BoardKeys, uid_key) == 57);
static_assert(static_cast<uint8_t>(UidSource::Unavailable) == 0);
static_assert(static_cast<uint8_t>(UidSource::BoardIdentity) == 1);
static_assert(static_cast<uint8_t>(UidSource::BoardOtp) == 2);

extern "C" const BoardKeys *pectin_keystore_init(const mbox::property::Channel *, uint32_t *revision,
                                                  bool (*prepare)() noexcept,
                                                  bool (*ethernet)(uint8_t *) noexcept,
                                                  void (*log)(const char *, const uint64_t *, size_t)) noexcept;

} // namespace pectin::keystore
