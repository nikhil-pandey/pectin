# Pectin USB driver

The [PCI bridge](src/bridge.rs) handles configuration access and routes each assigned BAR to an RP1 controller.
The [handoff code](src/handoff.rs) probes xHCI capabilities, configures DWC3 and waits for reset. The
[native driver](../../drivers/usb/apple_usb.cpp) owns the MMIO mappings, register accesses, delays and interrupts.

## Configuration ownership

C++ initializes the [bridge](../../drivers/usb/apple_usb_bridge.hpp) before any PCI callback runs. Its two
256-byte functions stay in native memory. Each [Rust call](src/ffi.rs) shares the initialized bridge for the
duration of the call. Writes also borrow the separate, immutable 256-byte mask.

All production accesses to these bytes after initialization go through Rust, including the BAR reads for interrupt
routing and startup. Keep plain C++ accesses confined to initialization and the separately built reference.
Shared callbacks use relaxed `AtomicU8` loads and stores so they can operate on the same storage without an
exclusive Rust borrow. A write reads the mask and current byte, stores the result, then advances to the next
address. A masked update or multi-byte transfer can still interleave with another callback.

## Verification

Run `bazelisk test //crates/driver-usb:tests` for the [direct Rust bridge checks](src/bridge/tests.rs),
the [PCI](../../tests/drivers/usb_bridge_test.cpp) and [controller](../../tests/drivers/usb_controller_test.cpp)
workloads against both implementations, Clippy and formatting. See [USB startup and credits](../../docs/apple-usb.md)
and the [Pi verification plan](../../docs/rust-migration.md#phase-15-usb-ethernet-and-bluetooth).
