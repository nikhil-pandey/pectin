# P105 · Initialize NVMe polled state in place

[Tracker](../README.md) / [Fixed](README.md) · Build · Found and corrected during `ce4d164`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

Adding the host memory module changed code generation in the ARM64 polled request entry. A 40-byte
result copy at offset `0x54` in `pectin_nvme_polled_request` selected a `memcpy` implementation that
used w18. XNU reserves x18. [P100](100-nvme-command-copy.md) records a separate command copy.

The [admission routine](../../../crates/driver-nvme/src/polled.rs) now initializes the caller's state
directly and returns the admission status. The [adapter](../../../crates/driver-nvme/src/ffi/polled.rs)
requires a private, initialized state record. Both synthetic links at `7362b7c` passed the
[instruction check](../../../kernel/interfaces/build.py). Repeat it after changes to the crate or compiler.
