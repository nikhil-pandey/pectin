# P061 · RTC writes may race if the lock allocation fails

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C++ · Seen at `56574c6`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

Review on December 27, 2026 found that [register_rtc](../../../drivers/rtc/rtc_bcm2712.cpp) continues to attach
the service if `kpi_IOLockAlloc()` returns null. [ScopedIoLock](../../../platform/bcm2712/io_sync.hpp) skips both
lock operations in that case. Concurrent clock and sysctl writes could then race on the calendar offset and
write history. No allocation failure or race was observed.

The [RTC port](../../rust-migration.md#phase-11-real-time-clock) preserves native lock ownership. Rust sees a copy
of the last successful write. That avoids borrowing shared state across firmware calls but does not serialize writers.

## Next check

Confirm the allocator's failure contract. If null is possible, simulate allocation failure and concurrent writers
on the host. Check whether the service can publish mutable clock state without a working lock and whether a failed
write can disturb the last successful timestamp.
