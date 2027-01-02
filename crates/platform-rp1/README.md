# Pectin RP1 platform discovery

The [endpoint probe](src/endpoint.rs) identifies RP1 through PCIe. The [interrupt code](src/msi.rs) programs the
message window and MSI-X routes. [Firmware queries](src/firmware.rs) check the interrupt descriptions for USB,
Ethernet and PCIe1. [Header discovery](src/firmware/header.rs) checks clocks, pin assignments and bus conflicts.

Run `bazelisk test //crates/platform-rp1:tests` for the [portable firmware cases](src/firmware/header/tests.rs)
and [PCIe register traces](../platform-pcie/src/tests.rs). The [endpoint checks](src/endpoint/tests.rs)
exercise bus selection and restoration. The [interrupt workloads](src/msi/tests.rs) cover BAR7 programming,
busy windows and MSI-X routing across both MIP banks. Native DMA lifetime and malformed property checks stay
in the [platform fixture](../../tests/drivers/platform_host_test.cpp).
The [local header suite](../../tests/drivers/run_header_tests.sh) supplies the same Rust checks with each board's
firmware and five modified trees. It also exercises the [boot console and USB tuning](../../tests/drivers/header_tree_native.cpp)
with those trees. Private firmware stays outside the Bazel inputs.
