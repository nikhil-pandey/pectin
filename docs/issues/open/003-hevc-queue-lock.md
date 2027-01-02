# P003 · HEVC queue contention could distort frame pacing

[Tracker](../README.md) / [Open](README.md) · Performance · Timing risk · Changed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The C feeder copied NAL bytes and synchronized the bitstream before taking the queue mutex. Rust takes the mutex
before appending bytes, reopening a changed session and preparing and synchronizing the submission. The cache sync
calls IOKit while holding the lock.

The worker waits for hardware outside the lock, then reacquires it before recording the picture cost in
`hardware_one`. Waiting behind the feeder can count as decode time. Higher costs could lead the pacer to drop
temporal layers unnecessarily. The changed lock scope is visible in source. No slowdown or extra drops were observed
in the host checks. [Reentry during a format change](050-hevc-format-reentry.md) deadlocked both engines
under controlled callback timing on the Mac. That experiment did not measure queue contention.

## Next check

Play the same high-bitrate stream and a stream with a format switch on the same Pi with both engines. Record
queue-lock wait, hardware completion time, reported picture cost and dropped frames. Compare steady playback and
format switches separately. Establish whether lock wait explains any reproducible difference before changing ownership.

## Code and checks

- [`engine.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/engine.c)
- [`engine.rs`](../../../crates/hevc-videotoolbox/src/engine.rs)
- [`engine_worker.rs`](../../../crates/hevc-videotoolbox/src/engine_worker.rs)
- [`engine_kernel.rs`](../../../crates/hevc-videotoolbox/src/engine_kernel.rs)
- [`pace.rs`](../../../crates/hevc-bitstream/src/pace.rs)
