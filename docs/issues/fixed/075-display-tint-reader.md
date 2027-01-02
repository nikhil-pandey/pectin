# P075 · Synchronize the display color inversion query

[Tracker](../README.md) / [Fixed](README.md) · Display · Seen at `fa7c578` · Fixed in `909e3a9`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 27, 2026, review of [selector 57](../../../drivers/display/display_bcm2712.cpp) for 26B131
found that it read shared color state under a per-client lock. A different connection could update the same
state through `set_tint` while [Rust](../../../crates/driver-display/src/scanout_ffi.rs) held a mutable borrow.

The query takes the existing swaps lock after the client lock, matching the writers. Before the swaps lock
exists, writes cannot run and the initial inversion flag is false. The [scanout workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp)
passed against both implementations. It does not exercise concurrent user clients.

## Next check

On the reference board, query each display from one connection during repeated color changes from another.
Verify that the reported state settles to the last applied value and that swaps and cursor updates continue.
