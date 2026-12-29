# P089 · Keep the division panic handler out of the NVMe revision formatter

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during the port based on `fb64a6e` · Fixed in `5450b71`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

During the NVMe port, the [ARM64 driver check](../../../kernel/interfaces/build.py) rejected
`driver_nvme.o`. An early draft of [`revision`](../../../crates/driver-nvme/src/identify.rs) divided
each version field by successive powers of ten. All five divisors were nonzero, but the compiler kept a
zero check. A call at `pectin_nvme_revision+0x10c` pulled in `panic_const_div_by_zero`, `panic_fmt` and
`rust_begin_unwind`. The affected code never shipped.

Like [`format_nvme_rev`](../../../drivers/storage/nvme/nvme_bcm2712.cpp), the formatter now divides by ten
and writes the digits in reverse order of extraction. It still omits the third field when it is zero and
terminates the string within the 16-byte buffer. The kernel build checks are unchanged.

## Verification

On December 28, 2026, `check_rust_object` reproduced the failure on the saved draft and accepted the
corrected full 26B131 and synthetic builds on Apple silicon running macOS 27.3 (26C62). Each corrected
NVMe object exported the 37 functions imported by the native driver and contained no panic handler.

The C++ and Rust formatters matched all 16 output bytes in 1,048,576 local comparisons, including the
terminator and untouched tail. The cases covered every major value with eight minor and tertiary pairs,
then every pair with eight major values. The [NVMe suite](../../../crates/driver-nvme/BUILD.bazel) passed
all five targets in default, release and native sanitizer builds. Reporting the revision of a live drive
still needs verification on the Pi.
