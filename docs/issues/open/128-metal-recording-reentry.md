# P128 · Recorded Metal commands call back into Rust through Objective-C

[Tracker](../README.md) / [Open](README.md) · Metal · Rust migration · Seen at `1d7d279c`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [Rust command runner](../../../crates/graphics-metal/src/recording_ffi/commands.rs) calls the native
encoder factory, replays the recording and ends the encoder before returning. The
[replay loop](../../../crates/graphics-metal/src/recording_ffi.rs) invokes the recorded selector through
`rv_rec_invoke` in [device.m](../../../graphics/metal/device.m). For example, a recorded
`dispatchThreadsPerTile:` reaches `pectin_cs_tile_start` on the application render encoder while Rust
is still replaying the command. Parallel encoder replay uses the same loop. A final release can also
enter a Rust disposal function through an Objective-C destructor.

The [WindowServer consumer](../../../crates/graphics-compositor/src/stream_ffi/replay.rs) can take a
similar route after its worker starts. `rv_ahead_do` sends `endEncoding`, which can reach
`mfws_submit_async`. The commit callback sends `rvCommit`, which can query `mf_stream_here`. Both
messages run inside a Rust call on the consumer thread. Starting a worker on a separate thread does
not prevent this later synchronous return.

December 30, 2026 · Linux ARM64 · 26B131 target. Source inspection established the synchronous route.
The direct symbol and function pointer argument checks cannot follow an Objective-C selector stored in
an invocation. No crash or incorrect rendered output was observed or inferred.

## Next check

Return the next operation to the native encoder before sending messages or releasing retained objects.
Review ownership across completion, failure and early destruction. Build the native and Rust replay
workloads. On the final Pi image compare deferred and parallel encoding with empty segments, tile draws,
barriers and event waits. Check reset order, command completion and exactly one release per retain.
