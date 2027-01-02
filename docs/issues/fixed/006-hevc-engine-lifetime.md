# P006 · HEVC calls now keep the engine alive during teardown

[Tracker](../README.md) / [Fixed](README.md) · Lifetime · Rust port · Landed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `35fe571`, the C finish, parameter update and mode query paths borrowed the engine without retaining it.
For example, destruction during asynchronous output could release the last worker reference while a caller in
`mhe_finish` was reacquiring the mutex.

The Rust entry points retain the live engine for each operation. New calls still need a live handle on entry.
The host comparison exercises nested finish and ordinary destruction separately. The specific race remains
unreproduced. An outstanding handle does not resolve [format-change reentry](../open/050-hevc-format-reentry.md).

## Pending verification

Overlap an outstanding finish with teardown from an output callback. Check that the final release happens after
the waiter returns, including during real asynchronous VideoToolbox output on the Pi.

## Code and checks

- [`engine.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/engine.c)
- [`engine_ffi.rs`](../../../crates/hevc-videotoolbox/src/engine_ffi.rs)
- [`engine_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c)
