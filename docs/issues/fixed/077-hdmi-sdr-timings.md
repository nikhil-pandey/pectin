# P077 · Initialize the SDR peak field in two HDMI timings

[Tracker](../README.md) / [Fixed](README.md) · Test · Seen at `cb35d71` · Fixed in `5230ff8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, Clang 23.1.8 rejected two [HDMI fixture](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/drivers/hdmi_kms_notify_test.cpp)
initializers on Apple silicon running macOS 27.3 (26C62). Both omitted `EdidTiming::hdr_peak`, triggering
`-Wmissing-designated-field-initializers` under `-Werror`. Both SDR modes now explicitly use the same zero
value as the [mailbox definition](../../../platform/bcm2712/vc_mailbox.hpp).

The [notification and rejection workload](../../../tests/drivers/run_hdmi_kms_notify.sh) passed with Apple
Clang and LLVM 23.1.8, each with its matching sanitizer runtime. Both C++ and Rust passed normal and forced
rejection checks on both ports. The driver and expected results are unchanged.
