#pragma once
// Test-only names for the original workload and its simulated register bank.
#include "../../crates/driver-rtc/native/rtc_policy.hpp"

namespace pectin::rtc {
extern "C" const uint32_t pectin_rtc_protocol[12];
const auto &[kMboxTagGetRtcReg, kMboxTagSetRtcReg,
             kRegTime, kRegAlarm, kRegAlarmPending, kRegAlarmEnable,
             kRegBbatChgVolts, kRegBbatChgVoltsMin, kRegBbatChgVoltsMax, kRegBbatVolts,
             kMinValidEpoch, kWriteDebounceUs] = pectin_rtc_protocol;

inline bool sanitize_utc_epoch(uint64_t seconds, uint32_t ns, uint32_t &out) noexcept {
    const auto epoch = pectin_rtc_epoch(seconds, ns);
    if (!epoch) return false;
    out = epoch;
    return true;
}
inline bool sanitize_signed_epoch(int64_t seconds, uint32_t &out) noexcept {
    return sanitize_utc_epoch(static_cast<uint64_t>(seconds), 0, out);
}
inline size_t format_voltage_mv(bool readable, uint32_t uv, char *buf, size_t cap) noexcept {
    return pectin_rtc_voltage(readable, uv, buf, cap);
}
} // namespace pectin::rtc
