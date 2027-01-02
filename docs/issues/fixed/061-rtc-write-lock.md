# P061 · RTC reads and writes could publish inconsistent times

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Inherited from C++ · Seen at `56574c6` · Fixed in `49b6ed7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

Inspection of [register_rtc](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) showed that the driver would attach
the service even if `kpi_IOLockAlloc()` returned null. [ScopedIoLock](../../../platform/bcm2712/io_sync.hpp) skips both
lock operations in that case. Concurrent clock and sysctl writes could then race on the calendar offset and
write history.

Even with a working lock, `offset_handler` released it after converting a sysctl offset to calendar time.
An IORTC writer could replace the offset before `store` reacquired the lock. The sysctl write could then set
the PMIC to its earlier time and save the other writer’s start. The
[RTC port](../../rust-migration.md#phase-11-real-time-clock) kept this native sequence. Passing Rust a copy
of the write history did not serialize the two operations.

Registration now requires a lock before attachment. The driver sets the service pointer before startup and
locks calendar initialization against IORTC writes. `store` holds the lock from offset conversion through the
firmware update and any saved start. The sysctl copies data outside the lock. `read_seconds` holds the same
lock while sampling and publishing, so an older sample cannot overwrite a newer write in IORegistry.

## Host verification

On December 27, 2026, a two-thread probe on Apple silicon running macOS 27.3 (26C62) simulated kernel calls.

| Trigger | Before (`e9e3ab8`) | After (`49b6ed7`) |
| --- | --- | --- |
| Lock allocation returned null | Service attached and registered three sysctls | No attachment, publication or sysctls |
| IORTC write during a sysctl update | Clock and saved start lost their expected 100-second separation | Difference remained 100 seconds |
| Reader sampled `1704067300` before a write of `1704067600` | IORegistry still showed `1704067300` after both calls returned | Clock and IORegistry both showed `1704067600` |

The corrected driver passed these checks and concurrent calendar setup in separate ASan/UBSan and TSan runs.
Only the native code was instrumented. Sysctl copy errors, write coalescing and retries behaved as before.

## Next check

On the 8 GB Pi 5, check time correction during startup and after a warm restart. With an unused alarm register,
compare the recovered calendar and monotonic times with the last successful update. Check that an enabled
firmware alarm remains intact.
