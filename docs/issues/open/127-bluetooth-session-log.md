# P127 · Bluetooth port logs may read another session's state

[Tracker](../README.md) / [Open](README.md) · Bluetooth · Inherited · Seen at `9929916`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [UART driver](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp) unlocks the port before reading the
BlueTool flag in the acquisition log and the byte totals in the release log. Release wakes the next
acquirer before unlocking. If the next client opens the port and starts I/O immediately, the totals
can change before the previous log reads them. An overlapping update could also race an unlocked read.

## Next check

Check how IOSerialFamily serializes acquisition, release and the worker. Compare the values at unlock
with the logged values during close and immediate reopen under traffic. If the overlap is possible,
evaluate copying the values under the lock and keeping log output outside it.

December 30, 2026 · Linux ARM64 · 26B131 target. Inspected the native lifetime and wake order.
No concurrent close or inaccurate log was observed at runtime.

January 2, 2027 · Linux ARM64 · 26B131 target. At `e10fc28b` the
[Rust service](../../../crates/driver-bluetooth/src/ffi/uart.rs) uses atomic accesses for the client
flag and counters. The [log calls](../../../crates/driver-bluetooth/src/ffi/port.rs) still read those
values after unlocking, so attribution to a specific session remains unverified.
