# Apple USB on RP1

Apple’s `AppleUSBXHCIPCI` driver manages both RP1 USB controllers. Each controller appears as a PCI device. The [interrupt router](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/platform/bcm2712/rp1_msi.cpp) combines [all event ring signals](https://github.com/raspberrypi/linux/blob/rpi-6.12.y/include/dt-bindings/mfd/rp1.h#L131-L140) for each controller into one level-triggered MSI-X vector and re-arms RP1 `IACK` after `AppleUSBXHCI::interruptOccurred` drains the event rings.

## USB startup

The two PCI BARs occupy a fixed 2 MiB window at PCI address `0x40000000`. Firmware chooses where RP1 appears
in CPU address space. A fixed CPU address let the handoff reach the controllers while Apple's PCI driver read
unrelated memory on a [4 GB Pi 5](issues/fixed/059-usb-capability-read.md).

The [Rust packer](../crates/tools-device-tree/src/usb.rs) reserves the PCI child address with an empty parent range.
Before IOKit enumerates PCI, [Stage 1](../crates/platform-rp1/src/stage1.rs) uses the same
[WIN0 and BAR1 translation](../crates/platform-rp1/src/endpoint.rs) as the driver. It writes the first controller's
address relative to `arm-io` and the length covering both controllers. Failed discovery or a window outside
`arm-io` leaves the length zero. This keeps the PCI layout stable across firmware configurations without
assuming that RAM size determines the address or changing Apple's capability traversal.

IOPCIFamily can assign the BARs in either order. The [Rust bridge](../crates/driver-usb/src/bridge.rs)
decodes PCI addresses and selects the controller by the assigned BAR’s offset in the window.
Rust initializes both 256-byte configuration spaces and the shared write mask at compile time.
The [XNU callbacks](../crates/driver-usb/src/controller.rs) pass PCI fields by value. Rust checks the
address and width and applies the mask one byte at a time. Individual bytes are atomic, but concurrent
callbacks can interleave during a masked update or a multi-byte transfer.
See the [bridge ownership rules](../crates/driver-usb/README.md).

The [handoff](../crates/driver-usb/src/handoff.rs) checks xHCI capabilities, applies the device tree’s DWC3
settings and waits for the controller to halt before issuing a reset. The [driver](../crates/driver-usb/src/controller.rs)
performs the register accesses and delays. See the
[port and hardware checks](rust-migration.md#phase-15-usb-ethernet-and-bluetooth).

- If the USB drive and an internal NVMe drive share APFS identifiers, macOS can fail to mount Preboot. Use one of those drives at a time.
- When booting from USB, the startup keystore persists in the drive's keystore partition. Pectin reads and writes it through Apple's `IOBlockStorageDriver`, below the mounted volumes. A drive without that partition keeps the keystore in memory, and credentials stored there are lost on restart.

## Source and credit

Pectin adapts [Cam396’s USB bridge for Project Malum](https://github.com/Cam396/ProjectMalum/blob/65bfb7f8b981480df144823606b36a1d17c553d5/docs/APPLE-USB-STACK.md).
Copyright (c) 2026 cam396. See [Project Malum’s MIT license and scope note](../third_party/licenses/cam396.txt).
The [Rust translation](../crates/driver-usb/src/bridge.rs) retains the address fields and BAR routing from
[Pectin’s PCI bridge](https://github.com/nikhil-pandey/pectin/blob/d70ea55fd96680104d2bfbef311228091fd5493d/drivers/usb/apple_usb_bridge.hpp).
The address logic dates to `0f46335` and the access rules to `fa7c578`. Rust now owns the initial contents
and mask from `d70ea55f`. The [pre-MMU helper](../crates/platform-rp1/src/stage1.rs) translates
`kernel/shim/usb_bridge.cpp` at `1d1bf1e6`, including the two adjacent BARs and the four-byte alignment
of the parent cells. The driver retains the corresponding [window constants](../crates/driver-usb/src/bridge.rs).
The [DMA planner](../crates/driver-usb/src/dma.rs) translates the segment, page and capacity decisions from
[the C++ adapter](https://github.com/nikhil-pandey/pectin/blob/0fdb947d10ba7e3ba42275db20cd4b72d81f9c59/drivers/usb/apple_usb_dma.cpp) at `0fdb947d`. The Rust segment traversal and
[cache maintenance](../crates/driver-usb/src/cache.rs) translate the
[adapter at `96b915a6`](https://github.com/nikhil-pandey/pectin/blob/96b915a67d8af403fa5d9c61bbafd399ac787e1e/drivers/usb/apple_usb_dma.cpp)
under the same Cam396 Project Malum MIT license. They preserve the device aperture, page splits, cache line
size, barrier order and cache-mode callback between invalidations. The Rust controller and cache modules also translate
[controller startup](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) and
[descriptor operations](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp)
from `a5fffc73`. The [ARM64 entry points](../crates/driver-usb/src/entries.rs) preserve both sets of register
and stack conventions, including tail calls to the original Apple methods.

| Project Malum | Pectin |
| --- | --- |
| [apple_usb.cpp](https://github.com/Cam396/ProjectMalum/blob/65bfb7f8b981480df144823606b36a1d17c553d5/malum-kext/apple_usb.cpp) | The [PCI bridge](../crates/driver-usb/src/bridge.rs) and [startup hooks](../crates/driver-usb/src/controller.rs) use RP1 discovery and a bounded [controller reset](../crates/driver-usb/src/handoff.rs). [DMA hooks](../crates/driver-usb/src/cache.rs) use Pectin’s PCIe window and [Darwin declarations](../kernel/runtime/darwin_abi.hpp). |
| [apple_usb_patches.py](https://github.com/Cam396/ProjectMalum/blob/65bfb7f8b981480df144823606b36a1d17c553d5/malum-kext/apple_usb_patches.py) and [gen_vma2_kpi.py](https://github.com/Cam396/ProjectMalum/blob/65bfb7f8b981480df144823606b36a1d17c553d5/malum-kext/gen_vma2_kpi.py) | [USB bindings and image checks](../kernel/interfaces/apple_usb.py) use Pectin’s [ABI bindings](../kernel/interfaces/bindings.py), [fileset reader](../kernel/fileset.py) and [ARM64 branch encoder](../kernel/translation/el1.py) to preserve the [chained import format](https://github.com/apple-oss-distributions/dyld/blob/main/include/mach-o/fixup-chains.h). |
| [apple_usb_dt.py](https://github.com/Cam396/ProjectMalum/blob/65bfb7f8b981480df144823606b36a1d17c553d5/malum-kext/apple_usb_dt.py) | The [kernel packer](../kernel/pack.py) adds [PCI bridge properties in Rust](../crates/tools-device-tree/src/usb.rs) translated from the [Python builder](../platform/device-tree/usb_bridge.py) at `78de17a`. It retains the frame checks, PCI ranges and interrupt routing. |

Hardware references include the [RP1 peripherals manual, section 6.2](https://pip-assets.raspberrypi.com/categories/892-raspberry-pi-5/documents/RP-008370-DS-1-rp1-peripherals.pdf#page=81), Raspberry Pi’s [RP1 USB nodes](https://github.com/raspberrypi/linux/blob/rpi-6.12.y/arch/arm64/boot/dts/broadcom/rp1.dtsi#L1060-L1110), [RP1 trigger modes](https://github.com/raspberrypi/linux/blob/rpi-6.12.y/drivers/mfd/rp1.c#L111-L131) and [BCM2712 MIP register layout](https://github.com/raspberrypi/linux/blob/rpi-6.12.y/drivers/irqchip/irq-bcm2712-mip.c#L14-L25).
