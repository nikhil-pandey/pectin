# P059 · Pi 5 panics while reading USB controller capabilities

[Tracker](../README.md) / [Fixed](README.md) · USB startup · Origin unknown · Seen at `67db4c3` · Fixed in `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Boot verified on 4 GB, USB input and 8 GB pending |

On December 27, 2026, a 4 GB Raspberry Pi 5 booted the [Mac-verified runtime](../../rust-migration.md#apple-silicon-host-verification)
for macOS 27.2.1 (26B131) from the built-in SD reader. Both attempts used the same verified 32 GB card, verbose
UART10 logging and HDMI. Firmware reported a 3 A supply. The first boot had a GL.iNet Comet connected over USB.
The second boot had its USB data cable disconnected. Both reached Darwin and reported both RP1 controllers ready.
Neither log showed a successful root mount.

CPU 2 on the first boot and CPU 1 on the second took a kernel data abort at `ml_io_read+0x114` with
`ESR 0x96000007`. The zero-slide 26B131 symbols identify the same call sequence on both boots.
`AppleUSBXHCI::start` called `getNextCapability`, which reached `AppleUSBXHCIPCI::regRead32` and
`ml_io_read32`. The Comet USB connection is unnecessary to reproduce the panic. No native comparison has
established whether the migration changed this behavior.

A third trial used [pctl](../../../crates/tools-lab/README.md) to deploy the kernel built at `2685fa3` and request
one Pectin boot from Linux. The Pi loaded the alternate kernel from the same SD card. CPU 2 reported the same
faulting instruction, syndrome and USB call sequence. The fault address ended in `0x027c` on this run and
`0x0034` on both earlier runs. These are low address bits, not verified offsets into a controller's registers.

## Diagnosis and verification on December 27, 2026

A diagnostic build based on `39db9a1` recorded PCIe2 WIN0 at `0x1f00000000..0x1f03ffffff`, PCI base zero
and RP1 BAR1 zero. The handoff read `HCCPARAMS1 = 0x0240fe6d` at both controllers, giving a first extended
capability at `0x900`. The fixed device tree sent Apple's reads to a different physical window.

| Controller | Handoff address | BAR0 | Apple mapping before correction |
| --- | --- | --- | --- |
| 0 | `0x1f00200000` | `0x40000000` | `0x1c00200000` |
| 1 | `0x1f00300000` | `0x40100000` | `0x1c00300000` |

Each mapping was 1 MiB. Apple's cached capability register and the first headers read as `0xdeaddead`.
The 26B131 driver started at offset `0x7ab4` after masking and advanced by `0x378` per header. Both walks
crossed the mapping at `0x1001e4`. The last logged request before the same data abort was at `0x20027c`.

With tracing removed, [Stage 1](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/kernel/shim/usb_bridge.cpp) populated the PCI range from live
[RP1 discovery](https://github.com/nikhil-pandey/pectin/blob/7d20ba5a32185d82c6ad24bb5907ab38a50b7aad/platform/bcm2712/rp1_endpoint.hpp). On Apple silicon, replaying both layouts gave
the expected 2 MiB ranges. A down link and out-of-range windows left the length zero. The RP1, USB, device
tree and fileset suites passed. The injected kernelcache matched the earlier `2685fa3` build byte for byte.

One `pctl` trial with the correction in `936d255` booted macOS 27.2.1 (26B131) from the same SD card.
UART showed all six USB port objects powering on, BSD root on the recorded SD partition and launchd startup.
Over SSH, IORegistry showed the expected `arm-io` offset `0xf00200000`, length `0x200000` and two active
`AppleUSBXHCIPCI` instances. The system mounted its APFS root and reached the graphical login screen.
A subsequent IORegistry check showed an active USB device under the first controller. Enumeration alone
does not establish that keyboard and pointer events reached the desktop.

## Next check

Verify keyboard and pointer input on the 4 GB board. Repeat the SD boot, controller, root mount and USB input
checks on the 8 GB reference board with the same image.

## Code and checks

- [Controller handoff](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) and [PCI configuration](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp)
- [Device tree ranges](../../../platform/device-tree/usb_bridge.py) and [Pi bring-up](../../../tests/pi/README.md)
