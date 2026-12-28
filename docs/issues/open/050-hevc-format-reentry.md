# P050 · A callback during an HEVC format switch may deadlock

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C · Present at `35fe571`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

In both `engine.c` at `35fe571` and the Rust engine, a format change can
drain outstanding output while holding the parser. A callback that reenters the parser could then wait for the
feeder while the feeder waits for the callback. Ordinary nested decode and finish are covered. Reentry during
a format change and nested destruction need focused reproduction. This port preserves the existing ordering.

## Next check

Change format with output still queued and reenter the decoder from the output callback. Check nested finish
and teardown separately with a bounded wait. Record the outstanding callbacks, feeder and worker state if progress
stops. Repeat under actual VideoToolbox delivery on the Pi. The [queue timing risk](003-hevc-queue-lock.md)
has a different trigger.

## Code and checks

- [`engine.c`](../../../media/hevc/src/engine.c)
- [`engine.rs`](../../../crates/hevc-videotoolbox/src/engine.rs)
- [`engine_worker.rs`](../../../crates/hevc-videotoolbox/src/engine_worker.rs)
- [`engine_parity.c`](../../../tests/hevc/engine_parity.c)
