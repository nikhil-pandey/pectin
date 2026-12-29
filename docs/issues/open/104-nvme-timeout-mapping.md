# P104 · NVMe timeout and DMA mapping lifetime

[Tracker](../README.md) / [Open](README.md) · Storage · Inherited from C++ · Seen at `077932b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

A controller may still own an outstanding command when the host deadline expires. The command's data
and page list must remain valid until completion or confirmed controller quiescence.

In the [native driver](../../../drivers/storage/nvme/nvme_bcm2712.cpp) at `37a253b`, a timeout could
mark the queue for reset in `release_io_slot` and release the slot. A later blocking claim handles the
reset. A write or an exhausted read retry can return to the caller without another claim. The request
can then leave the scope of its buffer mapping and report completion.

The [Rust request loop](../../../crates/driver-nvme/src/request.rs) and
[queue adapter](../../../crates/driver-nvme/src/ffi/io.rs) at `077932b` preserve this order. Inspection
has not established whether the controller can still access released memory at that point. No late DMA
or data corruption has been observed. [P073](073-nvme-polled-completions.md) tracks separate completion
queue consumers.

## Next check

Trace a delayed completion across the final read retry and a write timeout, with and without another
waiting caller. Compare the last possible DMA, reset completion, mapping release and IOKit completion.
Include single commands and batches. Reserve physical checks for disposable media in the final Pi pass.
