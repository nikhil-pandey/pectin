# P085 · Keep the HDMI AVI packet builder from using x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during the display port based on `97b4508` · Fixed in `2d23b15`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, the [ARM64 driver check](../../../kernel/interfaces/build.py) rejected
`ldrb w18, [x16, #0x2]` in the freestanding `memcpy` linked into `driver_display.o`. XNU reserves x18.
During integration of the mailbox mode list, the compiler emitted two 36-byte copies in
[`pectin_display_avi`](../../../crates/driver-display/src/link_ffi.rs) when returning the nine-word HDMI
AVI image. Checking only the functions imported by the mailbox missed the copies in the HDMI caller.

Inlining [`encode` and `metadata`](../../../crates/driver-display/src/link.rs) lets the compiler build the
image in the caller. The packet layout, checksum and register checks are unchanged. The Clang 18
[tint matrix link failure](../open/056-display-link.md) and the [Rust toolchain warning](../open/082-reserved-register.md)
remain open.

## Verification

On Apple silicon running macOS 27.3 (26C62), both the 26B131 production and synthetic driver builds with the
mode list from `85db49b` passed `check_rust_object`. Neither display object contained calls to `memcpy`. The release
[display suite](../../../crates/driver-display/BUILD.bazel) passed all 15 targets, including the
[HDMI caller](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/drivers/hdmi_kms_notify_test.cpp).

A local comparison checked eight resolutions, all 256 VIC byte values and both HDR settings.
All 4,096 return values and all nine output words matched the
[C++ implementation](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/drivers/display/output_signal.hpp) before and after inlining.
The build check runs on the host. Display output and mode changes still need verification on the Pi.
