# P128 · Run recorded Metal commands between Rust calls

[Tracker](../README.md) / [Fixed](README.md) · Metal · Rust migration · Fixed at `f7a7db80` and `c0288bd8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `1d7d279c` the [Rust command runner](../../../crates/graphics-metal/src/recording_ffi/commands.rs) calls the native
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

## Changes and evidence

At `f7a7db80`, [application replay](../../../crates/graphics-metal/src/recording.rs) returns a batch
and the number of resets before that batch. Objective-C creates, invokes and ends the encoder and
releases the objects. A parked event retains its position. A resumed command advances only after
the previous object has been released. Deallocation detaches the recording before the first release.

At `c0288bd8`, the detached WindowServer thread starts in Objective-C. Rust lends one published record
until the next call. The caller sends the messages and drains the autorelease pool before handing the
result back. Rust keeps the ticket and surface for held-swap completion and controls retries and release
of the stream lock.

December 30, 2026 · Linux ARM64 through `3854e084`. In both diagnostic modes the
[selector review](../../rust-ffi.md#objective-c-message-dispatch) found no invocation through the
recorder table. It found the WindowServer selectors only below the native thread entry. The four partial
Darwin links resolved the project imports. No executable tests ran. On the final Pi image compare deferred
and parallel encoding with empty segments, tile draws, barriers and event waits. Check reset order,
command completion, held swaps and exactly one release per retain.
