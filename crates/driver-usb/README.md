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

## DMA ranges

The [range calculations](src/dma.rs) translate the page splitting, descriptor limits and dedicated ring capacity
checks in [apple_usb_dma.cpp](../../drivers/usb/apple_usb_dma.cpp) at `0fdb947d`. They retain
[Cam396’s Project Malum credit](../../docs/apple-usb.md#source-and-credit), copyright (c) 2026 cam396,
under the [MIT license](../../third_party/licenses/cam396.txt).

Rust clips each transfer to its descriptor and returns a page plan in one call per physical segment. A standalone
output segment has no descriptor cursor. A range outside the 16 GiB physical aperture still advances the descriptor
cursor and skips cache maintenance. Native code queries the descriptor, translates each 16 KiB page separately and
performs the cache operations and barriers in order. The ring mapping keeps both invalidations around the cache
attribute change.

## Verification

Run `bazelisk test //crates/driver-usb:tests` for the [direct Rust bridge checks](src/bridge/tests.rs),
the [PCI](../../tests/drivers/usb_bridge_test.cpp) and [controller](../../tests/drivers/usb_controller_test.cpp)
workloads against both implementations, Clippy and formatting. See [USB startup and credits](../../docs/apple-usb.md)
and the [Pi verification plan](../../docs/rust-migration.md#phase-15-usb-ethernet-and-bluetooth).
