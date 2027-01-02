# P110 · Concurrent frame snapshots could reach the trace out of order

[Tracker](../README.md) / [Open](README.md) · Graphics · Seen at `dfb7704`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [V3D recorder](../../../crates/graphics-v3d/src/device_ffi.rs) snapshots and clears frame counters
before acquiring the lock for the trace file. A second caller could take a later snapshot and enter the
report lock first. The first report written could then describe the later frame and drain both callers'
trace bytes. The original [C recorder](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) also separated these steps.

The [WindowServer commit paths](../../../graphics/metal/device.m) take snapshots for direct swaps and
presentation. Establish whether consumers can overlap. If they can, compare snapshot sequence, trace
boundaries and the order of recorded lines during the final Pi pass with diagnostics enabled.
No reversed report or simultaneous consumer has been observed.
