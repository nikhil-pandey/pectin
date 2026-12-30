#pragma once
// Test-only names for the original workload and its simulated register bank.
#include "../../crates/driver-rtc/native/rtc_policy.hpp"
#include "mailbox_fixture.hpp"

namespace pectin::rtc {
// The simulated bank and timeline use the same inputs as rtc_bcm2712.hpp.
// The Rust framing test checks all register IDs and tags independently.
inline constexpr uint32_t kMboxRtcWords = 8;
inline constexpr uint32_t kRegTime = 0, kRegAlarm = 1, kRegAlarmEnable = 3;
inline constexpr uint32_t kRegBbatChgVolts = 4, kRegBbatChgVoltsMax = 6, kRegBbatVolts = 7;
inline constexpr uint32_t kMinValidEpoch = 1704067200;

// Replay one reply through the live clock operations. The transport has no
// context argument, so lend the frame on this thread until the call returns.
inline thread_local const uint32_t *pending_reply{};
inline void ignore_failure(bool, uint32_t, uint32_t, bool, const uint32_t *) noexcept {}

inline void replay(uint32_t *frame, uint32_t count) noexcept {
    if (!pending_reply || count != kMboxRtcWords) return;
    for (uint32_t i = 0; i < count; ++i) frame[i] = pending_reply[i];
}

inline constexpr Mailbox reply_mailbox{
    &mbox::property::SimulatedChannel<replay>::channel,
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
    const auto zero = []() noexcept -> uint64_t { return 0; };
    pending_reply = frame;
    const auto result = MailboxClock<reply_mailbox>{}.store(
        1796842731u, 0, nullptr, {zero, zero, [](uint32_t) noexcept {}});
    pending_reply = nullptr;
    return result.change == Change::stored;
}

// Keep the original register bank behind the same frame boundary as the driver.
template<class Firmware>
void respond(uint32_t *frame, uint32_t) noexcept {
    const bool ok = frame[2] == 0x00038087u ? Firmware::set(frame[5], frame[6])
                                            : Firmware::get(frame[5], frame[6]);
    if (!ok) return;
    frame[1] = 0x80000000u;
    frame[4] = 0x80000008u;
}

template<class Firmware>
inline constexpr Mailbox simulated_mailbox{
    &mbox::property::SimulatedChannel<respond<Firmware>>::channel,
    ignore_failure,
};

template<class Firmware>
struct Clock : MailboxClock<simulated_mailbox<Firmware>> {
    static inline thread_local uint64_t monotonic_us{}, now_us{};

    Change update(uint64_t seconds, uint32_t ns, uint64_t now, uint32_t &written) noexcept {
        now_us = now;
        const Operations ops{[]() noexcept { return monotonic_us; }, []() noexcept { return now_us; },
                             [](uint32_t) noexcept {}};
        const auto result = this->store(seconds, ns, nullptr, ops);
        if (result.change == Change::stored) written = result.written;
        return result.change;
    }
};

inline uint32_t uv_to_mv(uint32_t uv) noexcept {
    BatteryTelemetry battery{};
    battery.bbat_ok = true;
    battery.bbat_uv = uv;
    return pectin_rtc_report(battery, nullptr, 0).battery_mv;
}
inline bool is_battery_present(const BatteryTelemetry &battery) noexcept {
    return pectin_rtc_report(battery, nullptr, 0).present;
}
inline size_t format_battery_summary(const BatteryTelemetry &battery, char *buf, size_t cap) noexcept {
    return pectin_rtc_report(battery, buf, cap).length;
}
} // namespace pectin::rtc
