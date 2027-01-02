# P060 · RTC calendar arithmetic overflowed at extreme offsets

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Inherited from C++ · Seen at `56574c6` · Fixed in `ebd3d05`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 27, 2026, an Apple silicon host probe on macOS 27.3 (26C62) passed `INT64_MAX` microseconds
to two functions in [pmic_clock.hpp](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/drivers/rtc/pmic_clock.hpp). UBSan reported signed overflow in
`offset::to_calendar` when adding one monotonic microsecond and in `Clock::save_start` when adding 500,000
microseconds for rounding. Both returned false in that run. Signed overflow makes those results undefined.

The [Rust clock](../../../crates/driver-rtc/src/clock.rs) checks both additions. Both calls returned false
with the Bazel-built Rust library. Conversion leaves the output seconds and nanoseconds untouched and failed
rounding skips firmware access. The [sysctl handler](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) still stores the
requested offset in memory before conversion, so a read can return an offset that did not update the PMIC.
The [host suite](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_host_test.cpp) covers ordinary offsets and times before 1970.
No failure in normal operation has been observed.

## Reference correction

The C++ reference now checks both additions before using the sum. The
[production port](../../rust-migration.md#phase-11-real-time-clock) already rejected both inputs at `7009394`.
On December 27, 2026, the corrected C++ probes ran cleanly on the same Mac with ASan and nonrecovering UBSan.
Results matched Rust, including the underflow case with `INT64_MIN` and a monotonic value that casts to `-1`.
