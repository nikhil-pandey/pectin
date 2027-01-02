# P050 · Reentering the HEVC parser during a format switch deadlocks

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C · Present at `35fe571`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

Both `engine.c` at `35fe571` and the Rust engine drain outstanding output while holding the parser during a
format change. The feeder waits for a callback to return. If that callback needs the parser, it waits for
the feeder. The ordinary nested decode and finish checks do not force this ordering.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), a probe using the
[engine comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c) held the first asynchronous output callback open.
It started an 8-bit to 10-bit switch and waited for the feeder to block before calling `mhe_decode` or
`mhe_parameters` from the callback.

All four combinations of engine and callback operation hit the three-second timeout. In each stack capture,
the feeder waited in `settle` and the worker waited inside the reentrant call. Neither returned. The probe
used a simulated device and controlled callback timing. Whether VideoToolbox delivers this sequence during
playback on the Pi remains open.

## Next check

Require both calls and the format switch to complete under the same schedule. Check nested finish and
teardown separately with a bounded wait. On the Pi, trace callback order during a live VideoToolbox format
switch with output queued. Investigate [queue timing](003-hevc-queue-lock.md) separately.

## Code and checks

- [`engine.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/engine.c)
- [`engine.rs`](../../../crates/hevc-videotoolbox/src/engine.rs)
- [`engine_worker.rs`](../../../crates/hevc-videotoolbox/src/engine_worker.rs)
- [`engine_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c)
