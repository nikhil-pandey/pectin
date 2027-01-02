# Pectin USB driver

The [PCI bridge](src/bridge.rs) handles configuration access and routes each assigned BAR to an RP1 controller.
The [handoff code](src/handoff.rs) probes xHCI capabilities, configures DWC3 and waits for reset. The
[controller](src/controller.rs) owns the MMIO mappings, register accesses, delays and interrupts.

## Configuration ownership

Rust initializes the [bridge](src/bridge.rs) and its immutable 256-byte write mask at compile time. The XNU
callbacks pass PCI fields by value. The [controller](src/controller.rs) shares the two 256-byte functions across reads,
writes, interrupt routing and startup. It visits bytes in increasing address order using relaxed `AtomicU8` loads
and stores. A masked update or multi-byte transfer can still interleave with another callback.

The [window constants](src/bridge.rs) match the
[pre-MMU bridge](../platform-rp1/src/stage1.rs). The [DWC3 properties](../platform-firmware/src/usb.rs)
are read for both firmware nodes during interrupt discovery and passed to the controller probe.
See `drivers/usb/apple_usb_bridge.hpp` at `d70ea55f` for the previous configuration and mask initializers,
adapted from Cam396's Project Malum under the [MIT license](../../third_party/licenses/cam396.txt).

## DMA and cache maintenance

The [descriptor and range logic](src/dma.rs) and [ARM64 cache operations](src/cache.rs) translate
[apple_usb_dma.cpp](https://github.com/nikhil-pandey/pectin/blob/0fdb947d10ba7e3ba42275db20cd4b72d81f9c59/drivers/usb/apple_usb_dma.cpp) at `0fdb947d` and `96b915a6`. They retain
[Cam396’s Project Malum credit](../../docs/apple-usb.md#source-and-credit), copyright (c) 2026 cam396,
under the [MIT license](../../third_party/licenses/cam396.txt).

The XNU hooks borrow the live descriptor and dispatch its length and physical segment methods. Rust clips the
transfer to that length, requests CPU-physical segments and advances past ranges outside the 16 GiB aperture.
The descriptor path treats a zero physical address or segment length as an I/O error. A standalone output segment
can start at physical address zero.

Rust calls `ml_static_ptovirt` for each fragment within a 16 KiB page. It reads the cache line size from `CTR_EL0`
and brackets each clean or clean-and-invalidate pass with `DSB SY`. For dedicated rings, Rust checks the page
alignment and rounded capacity and issues both passes around the native write-combining callback. The second
pass also runs if the cache-mode change fails. Rust handles buffer allocation, logging and release.

## XNU entry points

The [entry instructions](src/entries.rs) preserve the register conventions for XNU calls. The controller can
run before ordinary driver startup. It calls the Rust storage and RP1 APIs directly to discover both controllers,
publish interrupt properties and acknowledge interrupts. The [build](../../kernel/interfaces/build.py) checks
the descriptor slots, required hook names, MSI frame placement and allowed kernel imports.

## Verification

Run `bazelisk test //crates/driver-usb:tests` for the [PCI bridge](src/bridge/tests.rs) and
[controller](src/handoff/tests.rs) cases, Clippy and formatting. The controller fixture checks native register
offsets against a 64 KiB map and drives the halt, reset and timeout sequences through the Rust register trait.
See [USB startup and credits](../../docs/apple-usb.md) and the
[Pi verification plan](../../docs/rust-migration.md#phase-15-usb-ethernet-and-bluetooth).
