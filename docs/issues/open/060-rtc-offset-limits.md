# P060 · RTC calendar arithmetic overflows at extreme offsets

[Tracker](../README.md) / [Open](README.md) · Correctness · Inherited from C++ · Seen at `56574c6`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 27, 2026, an Apple silicon host probe on macOS 27.3 (26C62) passed `INT64_MAX` microseconds
to two functions in [pmic_clock.hpp](../../../drivers/rtc/pmic_clock.hpp). UBSan reported signed overflow in
`offset::to_calendar` when adding one monotonic microsecond and in `Clock::save_start` when adding 500,000
microseconds for rounding. Both returned false in that run. Signed overflow makes those results undefined.

The [Rust clock](../../../crates/driver-rtc/src/clock.rs) checks both additions and rejects an unrepresentable
sum before writing any output or calling firmware. Both calls returned false with the Bazel-built Rust library.
The [host suite](../../../tests/drivers/rtc_host_test.cpp) covers ordinary offsets and times before 1970.
No failure in normal operation has been observed.

## Next check

If the C++ reference is corrected before retirement, repeat both calls under UBSan. Require false without
overflow and verify that the ordinary calendar and reboot cases still pass.
