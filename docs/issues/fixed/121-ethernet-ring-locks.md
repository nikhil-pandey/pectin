# P121 · Serialize Ethernet worker ring probes

[Tracker](../README.md) / [Fixed](README.md) · Ethernet · Inherited race exposed by the Rust migration

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `34a6d31` the [worker](../../../drivers/ethernet/eth_rp1_macb.cpp) checked the transmit cursors
before taking their lock. The wait predicate also read them without it. At `ad3a338` that could overlap
an [exclusive borrow](../../../crates/driver-ethernet/src/ffi/transmit.rs) of the tail during reclamation.
On receive, a change to input polling could invalidate the mode check before the worker read the tail.

At `944d09b` the worker takes the transmit lock for both checks. At `c414c65` the receive probe reads
the mode and descriptor under the receive lock. The worker may briefly wait for either lock. It releases
one before taking the other, holds neither while sleeping and rechecks pending interrupts under the
interrupt lock. Passing a tail copy alone would still permit a race on the native cursor.

December 30, 2026 · Linux ARM64 · 26B131 target. Reviewed the lock order independently and linked both
synthetic driver modes at `126a1bf` and `54b2741`. No concurrent workloads ran. On the reference Pi,
exercise full rings, simultaneous transmit and receive, input polling changes and the interrupt sleep
transition. Check for missed wakeups, repeated packet releases and stalls.
