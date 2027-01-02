# P049 · HEVC provider used unchecked objects and plane pointers

[Tracker](../README.md) / [Fixed](README.md) · Lifetime · Rust port · Landed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Partial | Pending |

The C provider at `35fe571` used CoreFoundation Create results and locked plane pointers
without first checking all return values. The Rust boundary rejects missing objects, failed buffer locks and invalid
row ranges before use. The provider fixture checks failed dictionary and number creation separately from the
comparison because passing null handles to CoreFoundation is invalid.

## Pending verification

Exercise failed buffer locks and invalid row ranges on the host. On the Pi verify successful VideoToolbox
registration, pixel-buffer access, decode output and balanced unlocks on cleanup.

## Code and checks

- [`provider.c`](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/media/hevc/src/provider.c)
- [`provider.rs`](../../../crates/hevc-videotoolbox/src/provider.rs)
- [`provider_ffi.rs`](../../../crates/hevc-videotoolbox/src/provider_ffi.rs)
- [`provider_parity.c`](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/hevc/provider_parity.c)
