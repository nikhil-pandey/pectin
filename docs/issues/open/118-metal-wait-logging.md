# P118 · Metal wait logging counters can race across queues

[Tracker](../README.md) / [Open](README.md) · Metal · Inherited · Seen at `a1a976a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

In `encodeWaitForEvent:value:`, two queues can report waits on separate command buffers concurrently.
The deferred and immediate diagnostic paths each read and increment a shared integer without a common
lock. Concurrent writes could race even when each queue has a single owner.

## Next check

Use distinct queues to encode concurrent waits for unreached values. Exercise each logging path separately,
check for races in a supported sanitizer build and check the 16-message limit for each diagnostic.

## Code and checks

December 30, 2026 · Linux ARM64 · 26B131 target. The [device](../../../graphics/metal/device.m) at
`a1a976a` and `5dd277d` accesses `gRvDeferLogs` and the local static `sLogs` outside the queue lock.
The [Rust queue](../../../crates/graphics-metal/src/recording_ffi/queue.rs) does not own either counter.
No concurrent workload ran.
