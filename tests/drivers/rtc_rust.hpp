#pragma once
// Test-only names for the original workload and its simulated register bank.
#include "../../crates/driver-rtc/native/rtc_policy.hpp"

namespace pectin::rtc {
// The simulated bank and timeline use the same inputs as rtc_bcm2712.hpp.
// The Rust framing test checks all register IDs and tags independently.
inline constexpr uint32_t kRegTime = 0, kRegAlarm = 1, kRegAlarmEnable = 3;
inline constexpr uint32_t kRegBbatChgVolts = 4, kRegBbatChgVoltsMax = 6, kRegBbatVolts = 7;
inline constexpr uint32_t kMinValidEpoch = 1704067200;

// Replay one reply through the live clock operations. The transport has no
// context argument, so lend the frame on this thread until the call returns.
inline thread_local const uint32_t *pending_reply{};
inline void ignore_failure(bool, uint32_t, uint32_t, bool, const uint32_t *) noexcept {}

inline constexpr Mailbox reply_mailbox{
    [](uint32_t *frame) noexcept {
        if (!pending_reply) return Reply::failed;
        for (uint32_t i = 0; i < kMboxRtcWords; ++i) frame[i] = pending_reply[i];
        return Reply::received;
    },
    ignore_failure,
};

inline bool parse_get_rtc_reg_response(const uint32_t *frame, uint32_t &value) noexcept {
    pending_reply = frame;
    const auto sample = pectin_rtc_sample(reply_mailbox);
    pending_reply = nullptr;
    if (!sample.readable) return false;
    value = sample.raw;
    return true;
}

inline bool parse_set_rtc_reg_response(const uint32_t *frame) noexcept {
    // Fresh history and the original request epoch always reach the mailbox.
    uint32_t written = 0;
    pending_reply = frame;
    const auto result = MailboxClock<reply_mailbox>{}.update(1796842731u, 0, 0, written);
    pending_reply = nullptr;
    return result == Change::stored;
}

// Keep the original register bank behind the same frame boundary as the driver.
template<class Firmware>
inline constexpr Mailbox simulated_mailbox{
    [](uint32_t *frame) noexcept {
        const bool ok = frame[2] == 0x00038087u ? Firmware::set(frame[5], frame[6])
                                                : Firmware::get(frame[5], frame[6]);
        if (!ok) return Reply::failed;
        frame[1] = 0x80000000u;
        frame[4] = 0x80000008u;
        return Reply::received;
    },
    ignore_failure,
};

template<class Firmware>
using Clock = MailboxClock<simulated_mailbox<Firmware>>;

inline bool sanitize_utc_epoch(uint64_t seconds, uint32_t ns, uint32_t &out) noexcept {
    const auto epoch = pectin_rtc_epoch(seconds, ns);
    if (!epoch) return false;
    out = epoch;
    return true;
}
inline bool sanitize_signed_epoch(int64_t seconds, uint32_t &out) noexcept {
    return sanitize_utc_epoch(static_cast<uint64_t>(seconds), 0, out);
}
} // namespace pectin::rtc
