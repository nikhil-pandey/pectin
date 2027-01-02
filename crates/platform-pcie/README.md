# Pectin BCM2712 PCIe windows

[RP1](../platform-rp1/src/ffi.rs) and [NVMe](../driver-nvme/src/controller.rs) share the BCM2712 inbound
window definitions and DMA address calculation in [Rust](src/lib.rs). The [native adapter](../../platform/bcm2712/pcie.hpp)
passes the PCIe register callbacks to RP1.
This safe `no_std` library has no native exports or panic handler. Each driver keeps its own static archive.

The 64 GiB BAR4 window on both root complexes exposes physical memory at bus address `1 << 36`. The existing
address conversion sets that bit with a bitwise OR. It leaves an address with the bit already set unchanged.

The [Rust fixtures](src/tests.rs) check the inbound register sequence, bus addresses, big-endian link
speed cells and arithmetic overflow. The link cases from `tests/drivers/platform_host_test.cpp` at `34b513bf`
distinguish a single Gen 3 cell from an eight-byte value and a missing property.
The [board cases](../platform-bcm2712/src/identity/tests.rs) check pin controller revisions. The IOKit
cases check [DMA lifetime](../kernel-iokit/src/dma/tests.rs) and [polling deadlines](../kernel-iokit/src/mmio/tests.rs).
The [DMA header](../kernel-iokit/native/dma.hpp) checks the empty and populated records at compile time.
The [storage fixture](../kernel-keystore/src/nvstore_host/locks.rs) checks the optional lock guard from `tests/drivers/hdmi_kms_notify_test.cpp` at `2160ada4`.

NVMe startup resets each queue pair before translating its physical addresses. For
[discard and unmap](../driver-nvme/src/trim.rs), the [native driver](../../drivers/storage/nvme/nvme_bcm2712.cpp)
reserves the shared DMA slot, copies the ranges and issues the store barrier. Rust translates the returned physical
address and encodes a Dataset Management command. Submission releases the same slot even if the command fails.

Run `bazelisk test //crates/platform-pcie:all //crates/platform-rp1:tests //crates/driver-nvme:tests` for the
hosted checks. Live controller verification remains in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
