# P073 · Check ownership of polled NVMe completions

[Tracker](../README.md) / [Open](README.md) · Storage · Inherited from C++ · Seen at `fa7c578`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 27, 2026, review of the [NVMe driver](../../../drivers/storage/nvme/nvme_bcm2712.cpp) for
26B131 found two consumers of the I/O completion queue. With interrupts enabled, `polled::start` takes
the I/O lock. The interrupt handler takes a separate interrupt lock before calling `reap_io_cq_locked`.
The source alone does not establish whether both consumers can run during a polled request. No lost or
duplicate completion was observed.

The [Rust queue interface](../../../crates/driver-nvme/src/ffi.rs) passes cursor fields by value. It makes
no exclusive borrow of live queue state across interrupt access. The port preserves the native locks.

## Next check

On the 8 GB Pi 5, trace queue head, phase, command ID and consumer during normal I/O and an interrupts-enabled
polled request. Establish whether macOS quiesces the interrupt consumer first. Each completion must reach its
owner once. The [host workload](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/nvme_host_test.cpp) covers queue arithmetic and command
ordering without a live interrupt source.
