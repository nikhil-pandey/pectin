# Pectin RP1 platform discovery

The [endpoint probe](src/endpoint.rs) identifies RP1 through PCIe. The [interrupt code](src/msi.rs) programs the
message window and MSI-X routes. [Firmware queries](src/firmware.rs) check the interrupt descriptions for USB,
Ethernet and PCIe1. [Header discovery](src/firmware/header.rs) checks clocks, pin assignments and bus conflicts.

RP1 requires an unused BAR7. If programming BAR7 fails on PCIe1, [NVMe](../../drivers/storage/nvme/nvme_bcm2712.cpp)
can reuse the firmware window. The driver checks the MIP1 page in the low remap word and reads that word again
for the enable bit only when the page matches.

Run `bazelisk test //crates/platform-rp1:tests` for the [portable firmware cases](src/firmware/header/tests.rs)
and [PCIe register traces](../platform-pcie/src/tests.rs). The [endpoint checks](src/endpoint/tests.rs)
exercise bus selection and restoration. The [interrupt workloads](src/msi/tests.rs) cover BAR7 programming,
busy windows and MSI-X routing across both MIP banks. Native DMA lifetime and malformed property checks stay
in the [platform fixture](../../tests/drivers/platform_host_test.cpp).
The [local header suite](../../tests/drivers/run_header_tests.sh) supplies the same Rust checks with each board's
firmware and five modified trees. It exercises the [boot console](src/boot/tests.rs) and
[USB tuning](../platform-firmware/src/usb.rs) with those trees. Private firmware stays outside the Bazel inputs.

## Early boot

The [Stage 1 archive](src/stage1.rs) links directly to the [boot assembly](../tools-image-builder/native/stage1.S.in)
before the MMU and kernel services are available. It shares the driver’s PCIe endpoint discovery and
[console selection](src/console.rs). The assembly receives the console route and request bits in separate
registers. Only the [early command-line parser](src/boot.rs) interprets console requests. The driver reserves
the header UART based on the firmware alias alone. See [USB bridge provenance](../../docs/apple-usb.md#source-and-credit)
and `1d1bf1e6` for the original C++ helpers.
