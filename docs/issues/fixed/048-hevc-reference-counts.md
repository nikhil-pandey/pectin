# P048 · HEVC reference counts could wrap with live owners

[Tracker](../README.md) / [Fixed](README.md) · Lifetime · Rust port · Landed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

At `35fe571`, native sample and parameter-set counts are 32-bit atomic integers.
Rust callers can forget retained handles indefinitely. Wrapping the counter would permit a final release with
live owners. Retention now stops on overflow before publishing another handle. No normal playback case is known
to reach this limit.

## How to verify

Inspect the increment at the maximum representable count. Confirm it fails before publishing a handle and
never wraps to zero. Verify ordinary retain and release sequences still free each object exactly once.

## Code and checks

- [`ffi.rs`](../../../crates/hevc-videotoolbox/src/ffi.rs)
- [`kept.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/kept.c)
- [`kept_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/kept_parity.c)
