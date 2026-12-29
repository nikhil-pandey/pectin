# P114 · Publish the Metal library mapping and length together

[Tracker](../README.md) / [Fixed](README.md) · Metal · Seen at `63f7599` · Fixed in `9d969cd`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [original library lookup](../../../graphics/metal/device.m) stored the first attempt, address and
length in separate unsynchronized variables. Concurrent pipeline creation could access the same library
without a common lock. A reader could observe an address before the corresponding length was visible.

The [Rust adapter](../../../crates/graphics-metal/src/metallib_ffi.rs) claims one open attempt per
library. It stores the length before publishing the address with release ordering. A reader acquires the
address before using the length. A lookup while a mapping is unavailable still returns a miss and a failed
open stays final. The native mapper retains the read-only mapping for the life of the plug-in.

On December 29, 2026, review on Linux ARM64 traced the first-use paths and checked the two Darwin object
builds with diagnostics on and off. No concurrent workload ran. During the final Pi pass, start render
and compute pipelines concurrently and check known origins, untagged functions and repeated lookups
after initialization against the installed 26B131 libraries.
