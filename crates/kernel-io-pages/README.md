# Pectin I/O page ranges

[IOKit](../kernel-iokit/src/ffi.rs) and [RP1 MSI setup](../platform-rp1/src/msi.rs) share the
[page calculation](src/lib.rs) from `kernel/runtime/vma2_kpi.hpp` at `e917dd99`. A safe `no_std` library keeps each driver's
native entry points and panic handler in its own static archive.

`IoPages::covering` takes a physical address, byte count and host page size minus one. The result records
the complete pages to map and the displacement of the requested byte in the first page. A zero length
rejects an empty request, address overflow or a rounded range covering the full address space.

Rust checks the four original 16 KiB page cases at compile time. The [native fixture](../../tests/drivers/kpi.cpp)
also checks them through the IOKit adapter and exercises register widths, mapping failures and metaclass registration.

[RP1](../../platform/bcm2712/rp1_msi.cpp) maps the host first and verifies the endpoint before planning the
MSI-X table, bridge and interrupt controller. The native mapper checks each range in that order, retaining
earlier mappings if a later range fails.

Run `bazelisk test //crates/kernel-io-pages:all //crates/kernel-iokit:tests //crates/platform-rp1:tests`
for the hosted checks. Hardware verification remains in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
