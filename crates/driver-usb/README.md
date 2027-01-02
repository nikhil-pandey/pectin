# Pectin USB driver

The [PCI bridge](src/bridge.rs) handles configuration access and routes each assigned BAR to an RP1 controller.
The [handoff code](src/handoff.rs) probes xHCI capabilities, configures DWC3 and waits for reset. The
[native driver](../../drivers/usb/apple_usb.cpp) owns the MMIO mappings, register accesses, delays and interrupts.

## Configuration ownership

Rust initializes the [bridge](src/bridge.rs) and its immutable 256-byte write mask at compile time. The native
callbacks pass PCI fields by value. The [driver](src/ffi.rs) shares the two 256-byte functions across reads,
writes, interrupt routing and startup. It visits bytes in increasing address order using relaxed `AtomicU8` loads
and stores. A masked update or multi-byte transfer can still interleave with another callback.

The [window constants](../../drivers/usb/apple_usb_bridge.hpp) match the
[pre-MMU bridge](../platform-rp1/src/stage1.rs). The [DWC3 properties](../platform-firmware/src/usb.rs)
are read for both firmware nodes during interrupt discovery and passed to the controller probe.
See `drivers/usb/apple_usb_bridge.hpp` at `d70ea55f` for the previous configuration and mask initializers,
adapted from Cam396's Project Malum under the [MIT license](../../third_party/licenses/cam396.txt).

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

Run `bazelisk test //crates/driver-usb:tests` for the [PCI bridge](src/bridge/tests.rs) and
[controller](src/handoff/tests.rs) cases, Clippy and formatting. The controller fixture checks native register
offsets against a 64 KiB map and drives the halt, reset and timeout sequences through the Rust register trait.
See [USB startup and credits](../../docs/apple-usb.md) and the
[Pi verification plan](../../docs/rust-migration.md#phase-15-usb-ethernet-and-bluetooth).
