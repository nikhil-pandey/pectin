# P116 · Check the Metal event listener list under its lock

[Tracker](../README.md) / [Fixed](README.md) · Metal · Inherited · Fixed at `41eaa75`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `0c3f727` the [event service](../../../graphics/metal/device.m) inserted and detached listeners under
`gEvLock`, but `rv_event_signal` checked the head before taking the lock. Another queue could change that
pointer concurrently. A Rust traversal also needs exclusive access to the list for the duration of the borrow.

At `41eaa75` every production signal wakes the address waiters and enters `rv_ev_fire`. The first listener
read now follows lock acquisition, including for an empty list. The service still releases the lock before
posting notifications. The Objective-C reference keeps the original check.

December 30, 2026 · Linux ARM64 · 26B131 target. Source and ARM64 object inspection verified the call
order. Both diagnostic settings built for ARM64 and Intel. No concurrent workload ran. In the final Pi pass,
race registration against local and shared signals and check each waiter resumes once. Track the independent
[notification allocation failure](../open/115-metal-event-delivery.md) separately.
