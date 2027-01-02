# P068 · Thermal watchdog discards the clock request result

[Tracker](../README.md) / [Open](README.md) · Cooling · Platform integration · Seen at `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Transition observed, clock verification pending |

The [thermal watchdog](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) checks temperature every five seconds.
On a threshold crossing it records the new state, calls `apply_locked`, discards the returned clock rates
and logs the policy limits. If a mailbox write fails or firmware returns an unexpected rate, the watchdog
skips subsequent samples in the same thermal state. Another clock change can reconcile V3D later.
The log cannot tell us whether firmware accepted the request.

## Verification on December 27, 2026

On a 4 GB Pi 5 running macOS 27.2.1 (26B131), firmware reported a maximum temperature of 85°C and
acknowledged 2,400 MHz ARM and 960 MHz V3D at startup. At 83.15°C UART reported limits of 2,400 and
800 MHz. No simultaneous measured rates or firmware throttle flags were captured. No failed write was
demonstrated on that boot.

The [policy](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/platform/bcm2712/clock_policy.hpp) enters the hot state at 82°C and clears it at
or below 72°C. Its ARM cap only reduces requests above 2,400 MHz. The governor owns ARM clock changes
while active. The [existing governor checks](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp) explicitly
expect the stock ceiling to stay unchanged. The mailbox suite and both C++ and Rust governor suites passed
on Apple silicon. These checks cover the policy arithmetic. They do not exercise watchdog write failures.
[Raspberry Pi firmware](https://www.raspberrypi.com/documentation/computers/raspberry-pi.html#frequency-management-and-thermal-control)
can independently reduce the clock. The stock ceiling alone does not establish a cooling failure.

## Next check

Exercise a rejected V3D write and an unexpected reply in a controlled host diagnostic, followed by another
sample in the same state. Check both entry and recovery. Distinguish a failed request from independent firmware
throttling. Verify that failures are observable and that a missed transition can recover without repeated
unnecessary clock writes. Compare the recorded limits, acknowledgements, measured rates and firmware flags
at a naturally occurring transition. Retain the [mailbox policy checks](https://github.com/nikhil-pandey/pectin/blob/520eb57e01ecbe7e44ecdcd0be7702dd995c7994/tests/drivers/mailbox_host_test.cpp)
and evaluate [boost duration](067-cpu-boost-duration.md) separately.
