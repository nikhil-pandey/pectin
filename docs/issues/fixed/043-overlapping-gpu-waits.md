# P043 · Concurrent GPU waits could return another job’s result

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Rust port · Landed in `8995a54`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `9d6b2a8`, the display can wait without the compositor lock. The writer wait
reads a shared error after querying the queue. A concurrent display timeout during that query made a failed
writer look unfinished in C and the first translation. The Rust backend now returns the status and fault from
each wait directly. Native code that shares diagnostics and queue counters with Rust uses matching atomic
accesses. The Rust queue regression interleaves a second thread during the fault query and checks both results.

## Pending verification

Overlap display and writer waits on the Pi and compare each queue result with its own completion or fault.
Confirm display timeouts do not mask failed writers or delay retirement.

## Code and checks

- [`iokit.rs`](../../../crates/graphics-v3d/src/iokit.rs)
- [`test_queue.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_queue.c)
- [`queue_iokit.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/queue_iokit.c)
