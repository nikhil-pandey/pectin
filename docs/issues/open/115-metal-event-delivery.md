# P115 · A failed notification allocation can leave a Metal waiter parked

[Tracker](../README.md) / [Open](README.md) · Metal · Inherited · Seen at `6a21f52`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [event service](../../../graphics/metal/device.m) removes ready listeners from its list in
`rv_ev_fire`. The immediate delivery path in `rv_event_when` also hands a listener to `rv_ev_post`.
If the allocation for a notification fails there, the function returns without scheduling delivery,
releasing the listener or putting it back on a list. A parked command queue may never receive its wakeup.
The earlier failure to allocate the listener itself follows a different path and wakes the queue directly.

## Next check

Exercise the two allocation failures separately for an already signaled event and for one signaled after
registration. Check the queue resumes, the callback runs once and the retained event and queue are released.
Include local and shared events in the final reference Pi pass.

## Code and checks

December 30, 2026 · Linux ARM64 · 26B131 target. Source review found the same early return at `34a6d31`
and `6a21f52`. The [Rust queue](../../../crates/graphics-metal/src/recording_ffi/queue.rs) leaves listener
delivery with the native service. No allocation failure or queue stall was reproduced during the local builds.
